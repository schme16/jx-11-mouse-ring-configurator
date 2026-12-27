//! Talking to BlueZ over D-Bus: finding rings, their battery and state, connecting, pairing and
//! reading what the ring says about itself.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

type Props = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RingInfo {
    pub path: String,
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub battery: Option<u8>,
    pub rssi: Option<i16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GattItem {
    pub service: String,
    pub characteristic: String,
    pub flags: Vec<String>,
    pub value: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adapter {
    pub path: String,
    pub powered: bool,
    pub discovering: bool,
}

pub struct Bluez {
    conn: Connection,
}

fn text(p: &Props, key: &str) -> String {
    p.get(key).and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or_default().to_string()
}

fn flag(p: &Props, key: &str) -> bool {
    p.get(key).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false)
}

fn err(e: zbus::Error) -> String {
    match &e {
        zbus::Error::MethodError(name, detail, _) => {
            let d = detail.clone().unwrap_or_default();
            match name.as_str() {
                "org.bluez.Error.Failed" if d.contains("le-connection-abort-by-local") || d.contains("Software caused connection abort") => {
                    "The ring did not answer. It is probably asleep: press any button on it, then try again.".into()
                }
                "org.bluez.Error.NotReady" => "Bluetooth is switched off.".into(),
                "org.bluez.Error.InProgress" => "Already working on it.".into(),
                "org.bluez.Error.AlreadyConnected" => "Already connected.".into(),
                "org.bluez.Error.AlreadyExists" => "Already paired.".into(),
                "org.bluez.Error.AuthenticationFailed" | "org.bluez.Error.AuthenticationCanceled" => {
                    "Pairing was refused. Hold the ring's button until its light flashes, then try again.".into()
                }
                "org.freedesktop.DBus.Error.NoReply" | "org.bluez.Error.ConnectionAttemptFailed" => {
                    "The ring did not answer. Press any button on it to wake it, then try again.".into()
                }
                _ if d.is_empty() => name.to_string(),
                _ => d,
            }
        }
        _ => e.to_string(),
    }
}

impl Bluez {
    pub fn new() -> Result<Bluez, String> {
        Connection::system().map(|conn| Bluez { conn }).map_err(|e| format!("Could not reach the system D-Bus: {e}"))
    }

    fn objects(&self) -> Result<Objects, String> {
        let p = Proxy::new(&self.conn, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager").map_err(err)?;
        p.call("GetManagedObjects", &()).map_err(|e| match e {
            zbus::Error::MethodError(ref n, ..) if n.as_str().contains("ServiceUnknown") => "The Bluetooth service (BlueZ) is not running.".to_string(),
            e => err(e),
        })
    }

    fn proxy(&self, path: &str, iface: &'static str) -> Result<Proxy<'_>, String> {
        Proxy::new(&self.conn, "org.bluez", path.to_string(), iface).map_err(err)
    }

    pub fn adapter(&self) -> Result<Option<Adapter>, String> {
        let objs = self.objects()?;
        let mut found: Vec<Adapter> = objs
            .iter()
            .filter_map(|(path, ifaces)| {
                let p = ifaces.get("org.bluez.Adapter1")?;
                Some(Adapter { path: path.to_string(), powered: flag(p, "Powered"), discovering: flag(p, "Discovering") })
            })
            .collect();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(found.into_iter().next())
    }

    /// Every device BlueZ knows whose name starts with the given text, connected ones first.
    pub fn rings(&self, name_prefix: &str) -> Result<Vec<RingInfo>, String> {
        let prefix = name_prefix.trim().to_lowercase();
        let objs = self.objects()?;
        let mut out: Vec<RingInfo> = objs
            .iter()
            .filter_map(|(path, ifaces)| {
                let d = ifaces.get("org.bluez.Device1")?;
                let mut name = text(d, "Name");
                if name.is_empty() {
                    name = text(d, "Alias");
                }
                if !name.to_lowercase().starts_with(&prefix) {
                    return None;
                }
                Some(RingInfo {
                    path: path.to_string(),
                    address: text(d, "Address"),
                    name,
                    paired: flag(d, "Paired"),
                    trusted: flag(d, "Trusted"),
                    connected: flag(d, "Connected"),
                    battery: ifaces.get("org.bluez.Battery1").and_then(|b| b.get("Percentage")).and_then(|v| v.downcast_ref::<u8>().ok()),
                    rssi: d.get("RSSI").and_then(|v| v.downcast_ref::<i16>().ok()),
                })
            })
            .collect();
        out.sort_by(|a, b| (!a.connected, !a.paired, &a.address).cmp(&(!b.connected, !b.paired, &b.address)));
        Ok(out)
    }

    pub fn connect(&self, path: &str) -> Result<(), String> {
        self.proxy(path, "org.bluez.Device1")?.call::<_, _, ()>("Connect", &()).map_err(err)
    }

    pub fn disconnect(&self, path: &str) -> Result<(), String> {
        self.proxy(path, "org.bluez.Device1")?.call::<_, _, ()>("Disconnect", &()).map_err(err)
    }

    /// Pairs, trusts and connects, which is everything a new ring needs.
    pub fn pair(&self, path: &str) -> Result<(), String> {
        let p = self.proxy(path, "org.bluez.Device1")?;
        match p.call::<_, _, ()>("Pair", &()) {
            Ok(()) => {}
            Err(zbus::Error::MethodError(ref n, ..)) if n.as_str() == "org.bluez.Error.AlreadyExists" => {}
            Err(e) => return Err(err(e)),
        }
        p.set_property("Trusted", true).map_err(|e| e.to_string())?;
        match p.call::<_, _, ()>("Connect", &()) {
            Ok(()) => Ok(()),
            Err(zbus::Error::MethodError(ref n, ..)) if n.as_str() == "org.bluez.Error.AlreadyConnected" => Ok(()),
            Err(e) => Err(err(e)),
        }
    }

    pub fn forget(&self, path: &str) -> Result<(), String> {
        let adapter = path.rsplit_once('/').map(|x| x.0).unwrap_or("/org/bluez/hci0").to_string();
        let dev = OwnedObjectPath::try_from(path.to_string()).map_err(|e| e.to_string())?;
        self.proxy(&adapter, "org.bluez.Adapter1")?.call::<_, _, ()>("RemoveDevice", &(dev,)).map_err(err)
    }

    pub fn set_powered(&self, adapter: &str, on: bool) -> Result<(), String> {
        self.proxy(adapter, "org.bluez.Adapter1")?.set_property("Powered", on).map_err(|e| e.to_string())
    }

    pub fn scan(&self, adapter: &str, on: bool) -> Result<(), String> {
        let p = self.proxy(adapter, "org.bluez.Adapter1")?;
        p.call::<_, _, ()>(if on { "StartDiscovery" } else { "StopDiscovery" }, &()).map_err(err)
    }

    /// The ring's services and characteristics, with the value of each one that can be read.
    /// Only reads: nothing is written to the ring.
    pub fn gatt(&self, device_path: &str) -> Result<Vec<GattItem>, String> {
        let objs = self.objects()?;
        let mut services: HashMap<String, String> = HashMap::new();
        for (path, ifaces) in &objs {
            if let Some(s) = ifaces.get("org.bluez.GattService1") {
                if path.as_str().starts_with(device_path) {
                    services.insert(path.to_string(), text(s, "UUID"));
                }
            }
        }
        let mut chars: Vec<(String, GattItem)> = Vec::new();
        for (path, ifaces) in &objs {
            let Some(c) = ifaces.get("org.bluez.GattCharacteristic1") else { continue };
            if !path.as_str().starts_with(device_path) {
                continue;
            }
            let service_path = path.as_str().rsplit_once('/').map(|x| x.0).unwrap_or_default();
            let flags: Vec<String> = c.get("Flags").and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<String>::try_from(v).ok()).unwrap_or_default();
            let value = if flags.iter().any(|f| f == "read") {
                let opts: HashMap<&str, Value<'_>> = HashMap::new();
                self.proxy(path.as_str(), "org.bluez.GattCharacteristic1").ok().and_then(|p| p.call::<_, _, Vec<u8>>("ReadValue", &(opts,)).ok())
            } else {
                None
            };
            chars.push((
                path.to_string(),
                GattItem { service: services.get(service_path).cloned().unwrap_or_default(), characteristic: text(c, "UUID"), flags, value },
            ));
        }
        chars.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(chars.into_iter().map(|c| c.1).collect())
    }
}

/// The short form of a Bluetooth base UUID ("180f"), or the whole thing when it is not one.
pub fn short_uuid(uuid: &str) -> String {
    let u = uuid.to_lowercase();
    if u.len() == 36 && u.starts_with("0000") && u.ends_with("-0000-1000-8000-00805f9b34fb") {
        u[4..8].to_string()
    } else {
        u
    }
}

pub fn uuid_name(uuid: &str) -> &'static str {
    match short_uuid(uuid).as_str() {
        "1800" => "Generic Access",
        "1801" => "Generic Attribute",
        "180a" => "Device Information",
        "180f" => "Battery",
        "1812" => "Human Interface Device",
        "ae30" => "JieLi data channel (vendor)",
        "ae40" => "JieLi second channel (vendor)",
        "2a05" => "Service Changed",
        "2a19" => "Battery Level",
        "2a23" => "System ID",
        "2a24" => "Model",
        "2a25" => "Serial Number",
        "2a26" => "Firmware Version",
        "2a27" => "Hardware Version",
        "2a28" => "Software Version",
        "2a29" => "Maker",
        "2a2a" => "Regulatory Data",
        "2a50" => "PnP ID",
        "ae01" | "ae03" | "ae41" => "Vendor write",
        "ae02" | "ae04" | "ae42" => "Vendor notify",
        "ae05" => "Vendor indicate",
        "ae10" => "Vendor read/write",
        _ => "",
    }
}

/// Shows a characteristic value the way it is most likely meant: text, a PnP ID, or bytes.
pub fn show_value(uuid: &str, v: &[u8]) -> String {
    let hex = || v.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
    match short_uuid(uuid).as_str() {
        "2a19" if v.len() == 1 => format!("{}%", v[0]),
        "2a50" if v.len() == 7 => format!(
            "vendor {:04x}, product {:04x}, version {:x}.{:x}.{:x} ({})",
            u16::from_le_bytes([v[1], v[2]]),
            u16::from_le_bytes([v[3], v[4]]),
            v[6],
            v[5] >> 4,
            v[5] & 15,
            if v[0] == 1 { "Bluetooth SIG id" } else { "USB id" }
        ),
        _ if v.is_empty() => "empty".into(),
        _ if v.iter().all(|b| (0x20..0x7f).contains(b)) => String::from_utf8_lossy(v).to_string(),
        _ => hex(),
    }
}

/// Puts up a desktop notification. Failing to is not worth reporting.
pub fn notify(summary: &str, body: &str) {
    let Ok(conn) = Connection::session() else { return };
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let actions: Vec<&str> = Vec::new();
    let _ = conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &("JX11 Control", 0u32, "input-mouse", summary, body, actions, hints, 8000i32),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_values() {
        assert_eq!(short_uuid("0000180F-0000-1000-8000-00805F9B34FB"), "180f");
        assert_eq!(show_value("00002a29-0000-1000-8000-00805f9b34fb", b"zhuhai_jieli"), "zhuhai_jieli");
        assert_eq!(show_value("00002a50-0000-1000-8000-00805f9b34fb", &[1, 0xac, 5, 0x20, 2, 0x10, 1]), "vendor 05ac, product 0220, version 1.1.0 (Bluetooth SIG id)");
        assert_eq!(show_value("0000ae10-0000-1000-8000-00805f9b34fb", &[0, 0, 0, 0]), "00 00 00 00");
    }
}
