//! Sends the show to the Eurolite USB-DMX512 PRO (MK2) from a background thread.

use crate::show::{DMX_CHANNELS, Show, write_file};
use serialport::{SerialPort, SerialPortType, StopBits};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A full packet needs about 23 ms on the wire at 250000 baud, so 30 per second fits.
const FRAME: Duration = Duration::from_millis(33);
const RESCAN: Duration = Duration::from_secs(2);

pub enum Status {
    NotFound,
    Connected,
    Failed(String),
}

pub struct Shared {
    pub show: Show,
    /// The project file. Changes are saved to it by themselves.
    pub file: PathBuf,
    pub status: Status,
    pub ports: Vec<String>,
    /// Problem with the show file, shown to the user.
    pub notice: Option<String>,
    /// Why Companion control is not reachable.
    pub network_error: Option<String>,
}

pub fn packet(dmx: &[u8; DMX_CHANNELS]) -> Vec<u8> {
    let length = (DMX_CHANNELS + 1) as u16; // start code + channels
    let mut packet = vec![0x7E, 0x06];
    packet.extend(length.to_le_bytes());
    packet.push(0x00); // DMX start code
    packet.extend(dmx);
    packet.push(0xE7);
    packet
}

/// FTDI chips, plus the Microchip ID that QLC+ lists for the first Eurolite PRO.
fn looks_like_interface(vid: u16, pid: u16) -> bool {
    vid == 0x0403 || (vid, pid) == (0x04D8, 0xFA63)
}

/// USB serial ports as (name, probably the DMX interface).
fn usb_ports() -> Vec<(String, bool)> {
    let ports = serialport::available_ports().unwrap_or_default();
    ports
        .into_iter()
        // macOS lists every port twice; the tty. one can hang on open.
        .filter(|p| !p.port_name.starts_with("/dev/tty."))
        .filter_map(|p| match p.port_type {
            SerialPortType::UsbPort(usb) => {
                Some((p.port_name, looks_like_interface(usb.vid, usb.pid)))
            }
            _ => None,
        })
        .collect()
}

fn choose_port(ports: &[(String, bool)], by_hand: Option<&str>) -> Option<String> {
    let picked = ports.iter().find(|(name, _)| Some(name.as_str()) == by_hand);
    picked.or_else(|| ports.iter().find(|(_, likely)| *likely)).map(|(name, _)| name.clone())
}

fn open(name: &str) -> serialport::Result<Box<dyn SerialPort>> {
    let mut port = serialport::new(name, 250_000)
        .stop_bits(StopBits::Two)
        .timeout(Duration::from_millis(500))
        .open()?;
    port.write_request_to_send(false)?;
    Ok(port)
}

pub fn spawn(shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        let mut port: Option<(String, Box<dyn SerialPort>)> = None;
        let mut last_scan: Option<Instant> = None;
        let mut last_tick = Instant::now();
        let mut saved = {
            let shared = shared.lock().unwrap();
            (shared.file.clone(), shared.show.to_json())
        };
        loop {
            let start = Instant::now();

            if last_scan.is_none_or(|t| t.elapsed() >= RESCAN) {
                last_scan = Some(start);
                let ports = usb_ports();
                let by_hand = shared.lock().unwrap().show.port.clone();
                let wanted = choose_port(&ports, by_hand.as_deref());
                let mut status = None;
                if port.as_ref().map(|(name, _)| name) != wanted.as_ref() {
                    port = None;
                    status = Some(match wanted {
                        None => Status::NotFound,
                        Some(name) => match open(&name) {
                            Ok(p) => {
                                port = Some((name, p));
                                Status::Connected
                            }
                            Err(e) => Status::Failed(e.to_string()),
                        },
                    });
                } else if port.is_none() {
                    status = Some(Status::NotFound);
                }

                let current = {
                    let mut shared = shared.lock().unwrap();
                    shared.ports = ports.into_iter().map(|(name, _)| name).collect();
                    if let Some(status) = status {
                        shared.status = status;
                    }
                    (shared.file.clone(), shared.show.to_json())
                };
                if current != saved {
                    match write_file(&current.0, &current.1) {
                        Ok(()) => saved = current,
                        Err(e) => {
                            shared.lock().unwrap().notice =
                                Some(format!("Your show could not be saved: {e}"));
                        }
                    }
                }
            }

            let dmx = {
                let mut shared = shared.lock().unwrap();
                shared.show.tick(last_tick.elapsed().as_secs_f32());
                last_tick = Instant::now();
                shared.show.render()
            };
            if let Some((_, p)) = &mut port
                && let Err(e) = p.write_all(&packet(&dmx))
            {
                port = None;
                shared.lock().unwrap().status = Status::Failed(e.to_string());
            }

            std::thread::sleep(FRAME.saturating_sub(start.elapsed()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_matches_the_eurolite_protocol() {
        let mut dmx = [0; DMX_CHANNELS];
        dmx[0] = 11;
        dmx[511] = 22;
        let p = packet(&dmx);
        assert_eq!(p.len(), 518);
        assert_eq!(p[..6], [0x7E, 0x06, 0x01, 0x02, 0x00, 11]);
        assert_eq!(p[516..], [22, 0xE7]);
    }

    #[test]
    fn port_choice_prefers_the_user_then_the_interface() {
        let ports = [("other".to_string(), false), ("dmx".to_string(), true)];
        assert_eq!(choose_port(&ports, None).as_deref(), Some("dmx"));
        assert_eq!(choose_port(&ports, Some("other")).as_deref(), Some("other"));
        assert_eq!(choose_port(&ports, Some("unplugged")).as_deref(), Some("dmx"));
        assert_eq!(choose_port(&ports[..1], None), None);
    }
}
