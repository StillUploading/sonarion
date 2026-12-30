//! Gestion Bluetooth LE via BlueZ (D-Bus / zbus) pour les casques JBL.
//! On se connecte uniquement à l'interface LE/GATT du casque : la connexion
//! audio Bluetooth classique (A2DP) n'est jamais touchée.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use zbus::message::Type as MsgType;
use zbus::proxy::Proxy;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use crate::protocol::*;

pub const JBL_NOTIFY_UUID: &str = "65786365-6c70-6f69-6e74-2e636f6d0001";
pub const JBL_WRITE_UUID: &str = "65786365-6c70-6f69-6e74-2e636f6d0002";

#[derive(Clone, Debug)]
pub struct BleDevice {
    pub address: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Default)]
pub struct Shared {
    pub devices: Vec<BleDevice>,
    pub scanning: bool,
    pub connected_addr: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub state: DeviceState,
}

pub enum Cmd {
    RefreshDevices,
    Connect(String),
    Disconnect,
    RefreshState,
    SetSafeSound(bool),
    SetEqPreset(u8),
    SetSmartMode(usize),
    SetVoiceAware(u8),
    SetAutoOff(bool, u16),
    SetVoicePromptLanguage(bool),
}

enum Event {
    Cmd(Cmd),
    Notify(Vec<u8>),
    Tick,
}

struct ConnState {
    addr: String,
    write_char: Proxy<'static>,
    notify_task: tokio::task::JoinHandle<()>,
}

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

pub fn spawn(shared: Arc<Mutex<Shared>>) -> UnboundedSender<Cmd> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Cmd>();
    std::thread::Builder::new()
        .name("jbl-ble".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    if let Ok(mut s) = shared.lock() {
                        s.error = Some(format!("Runtime tokio: {e}"));
                    }
                    return;
                }
            };
            rt.block_on(async move {
                let _ = run(shared, cmd_rx).await;
            });
        })
        .ok();
    cmd_tx
}

fn set_error(shared: &Arc<Mutex<Shared>>, msg: impl Into<String>) {
    if let Ok(mut s) = shared.lock() {
        let m = msg.into();
        s.error = Some(m.clone());
        s.status = m;
    }
}

async fn managed_objects(conn: &Connection) -> zbus::Result<Objects> {
    let proxy = Proxy::new(
        conn,
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
    )
    .await?;
    let reply = proxy.call_method("GetManagedObjects", &()).await?;
    reply.body().deserialize::<Objects>()
}

fn prop<T: TryFrom<OwnedValue>>(props: &HashMap<String, OwnedValue>, key: &str) -> Option<T> {
    props.get(key)?.try_clone().ok()?.try_into().ok()
}

fn is_jbl_le_device(name: &str, addr_type: &str, uuids: &[String]) -> bool {
    let looks_jbl = name.to_uppercase().contains("JBL");
    let has_jbl_service = uuids
        .iter()
        .any(|u| u.starts_with("65786365") || u.eq_ignore_ascii_case("0000fddf-0000-1000-8000-00805f9b34fb"));
    // Les casques JBL en mode app sont en LE (adresse aléatoire) et/ou exposent le service Harman.
    (looks_jbl || has_jbl_service) && (addr_type == "random" || has_jbl_service)
}

async fn list_devices(conn: &Connection) -> Vec<BleDevice> {
    let mut out = Vec::new();
    let objs = match managed_objects(conn).await {
        Ok(o) => o,
        Err(_) => return out,
    };
    for (path, ifaces) in objs.iter() {
        let Some(props) = ifaces.get("org.bluez.Device1") else {
            continue;
        };
        let addr: String = match prop(props, "Address") {
            Some(a) => a,
            None => continue,
        };
        let name: String = prop::<String>(props, "Name")
            .or_else(|| prop::<String>(props, "Alias"))
            .unwrap_or_default();
        let addr_type: String = prop(props, "AddressType").unwrap_or_default();
        let uuids: Vec<String> = prop(props, "UUIDs").unwrap_or_default();
        let connected: bool = prop(props, "Connected").unwrap_or(false);
        let linked = prop::<bool>(props, "ServicesResolved").unwrap_or(false);
        if !is_jbl_le_device(&name, &addr_type, &uuids) {
            continue;
        }
        let _ = path;
        out.push(BleDevice {
            address: addr,
            name: if name.is_empty() {
                "JBL Headphones".to_string()
            } else {
                name
            },
            connected: connected && linked,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.address.cmp(&b.address)));
    out.dedup_by(|a, b| a.address == b.address);
    out
}

async fn refresh_devices(conn: &Connection, shared: &Arc<Mutex<Shared>>) {
    let devices = list_devices(conn).await;
    if let Ok(mut s) = shared.lock() {
        s.devices = devices;
    }
}

async fn start_scan(conn: &Connection, shared: &Arc<Mutex<Shared>>, scan_until: &mut Option<Instant>) -> bool {
    let _ = stop_scan_if_running(conn).await;
    let adapter_path = match find_adapter(conn).await {
        Some(p) => p,
        None => {
            set_error(shared, "No Bluetooth adapter found");
            return false;
        }
    };
    let proxy = match Proxy::new(conn, "org.bluez", adapter_path.as_str(), "org.bluez.Adapter1").await {
        Ok(p) => p,
        Err(e) => {
            set_error(shared, format!("Bluetooth adapter: {e}"));
            return false;
        }
    };
    let mut filter: HashMap<&str, Value> = HashMap::new();
    filter.insert("Transport", Value::from("le"));
    filter.insert("DuplicateData", Value::from(true));
    let _ = proxy.call_method("SetDiscoveryFilter", &(filter,)).await;
    let ok = match proxy.call_method("StartDiscovery", &()).await {
        Ok(_) => true,
        Err(e) => {
            let s = e.to_string();
            // Already discovering is fine
            !s.contains("InProgress")
        }
    };
    if ok {
        *scan_until = Some(Instant::now() + Duration::from_secs(6));
        if let Ok(mut s) = shared.lock() {
            s.scanning = true;
            s.error = None;
            if s.status.is_empty() || s.status.starts_with("Scan") {
                s.status = "Scanning for JBL devices…".into();
            }
        }
    } else {
        set_error(shared, "Unable to start Bluetooth scan");
    }
    ok
}

async fn stop_scan_if_running(conn: &Connection) -> zbus::Result<()> {
    if let Some(path) = find_adapter(conn).await {
        let proxy = Proxy::new(conn, "org.bluez", path.as_str(), "org.bluez.Adapter1").await?;
        proxy.call_method("StopDiscovery", &()).await?;
    }
    Ok(())
}

async fn find_adapter(conn: &Connection) -> Option<String> {
    let objs = managed_objects(conn).await.ok()?;
    for (path, ifaces) in objs.iter() {
        if ifaces.contains_key("org.bluez.Adapter1") {
            return Some(path.to_string());
        }
    }
    None
}

async fn write_bytes(cs: &ConnState, data: &[u8]) -> zbus::Result<()> {
    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("type", Value::from("request"));
    cs.write_char
        .call_method("WriteValue", &(data, opts))
        .await
        .map(|_| ())
}

async fn send(cs: &ConnState, data: &[u8], shared: &Arc<Mutex<Shared>>) -> bool {
    match write_bytes(cs, data).await {
        Ok(()) => true,
        Err(e) => {
            let msg = e.to_string();
            if !msg.contains("InProgress") {
                set_error(shared, format!("Bluetooth write error: {msg}"));
            }
            false
        }
    }
}

struct FoundChars {
    notify: String,
    write: String,
}

fn find_chars(objs: &Objects, dev_path: &str) -> Option<FoundChars> {
    let mut notify = None;
    let mut write = None;
    for (path, ifaces) in objs.iter() {
        let p = path.as_str();
        if !p.starts_with(dev_path) {
            continue;
        }
        if let Some(ch) = ifaces.get("org.bluez.GattCharacteristic1") {
            let uuid: String = match prop(ch, "UUID") {
                Some(u) => u,
                None => continue,
            };
            if uuid.eq_ignore_ascii_case(JBL_NOTIFY_UUID) {
                notify = Some(p.to_string());
            } else if uuid.eq_ignore_ascii_case(JBL_WRITE_UUID) {
                write = Some(p.to_string());
            }
        }
    }
    Some(FoundChars {
        notify: notify?,
        write: write?,
    })
}

async fn device_path_for(conn: &Connection, addr: &str) -> Option<String> {
    let objs = managed_objects(conn).await.ok()?;
    for (path, ifaces) in objs.iter() {
        if let Some(props) = ifaces.get("org.bluez.Device1") {
            if let Some(a) = prop::<String>(props, "Address") {
                if a.eq_ignore_ascii_case(addr) {
                    return Some(path.to_string());
                }
            }
        }
    }
    None
}

async fn disconnect_le(conn: &Connection, addr: &str) {
    if let Some(path) = device_path_for(conn, addr).await {
        if let Ok(proxy) = Proxy::new(conn, "org.bluez", path.as_str(), "org.bluez.Device1").await {
            let _ = proxy.call_method("Disconnect", &()).await;
        }
    }
}

async fn do_connect(
    conn: &Connection,
    shared: &Arc<Mutex<Shared>>,
    ev_tx: &UnboundedSender<Event>,
    addr: &str,
) -> Option<ConnState> {
    if let Ok(mut s) = shared.lock() {
        s.status = format!("Connecting to {addr}…");
        s.error = None;
        s.connected_addr = None;
    }

    let Some(dev_path) = device_path_for(conn, addr).await else {
        set_error(shared, format!("Device {addr} not found in BlueZ"));
        return None;
    };

    // Déjà connecté en LE ? (par exemple connexion laissée active par une session précédente)
    let mut already_connected = false;
    if let Ok(objs) = managed_objects(conn).await {
        for (p, ifaces) in objs.iter() {
            if p.as_str() == dev_path {
                if let Some(props) = ifaces.get("org.bluez.Device1") {
                    already_connected = prop::<bool>(props, "Connected").unwrap_or(false)
                        && prop::<bool>(props, "ServicesResolved").unwrap_or(false);
                }
            }
        }
    }

    let mut connect_error: Option<String> = None;
    if !already_connected {
        let dev_proxy = match Proxy::new(conn, "org.bluez", dev_path.as_str(), "org.bluez.Device1").await {
            Ok(p) => p,
            Err(e) => {
                set_error(shared, format!("Device interface error: {e}"));
                return None;
            }
        };
        if let Err(e) = dev_proxy.call_method("Connect", &()).await {
            let msg = e.to_string();
            if !msg.contains("AlreadyConnected")
                && !msg.contains("Already Connected")
                && !msg.contains("InProgress")
            {
                connect_error = Some(msg);
            }
        }
    }

    // Attendre que les services GATT soient résolus et que les caractéristiques JBL existent.
    let deadline = Instant::now() + Duration::from_secs(20);
    let chars = loop {
        if let Ok(objs) = managed_objects(conn).await {
            if let Some(c) = find_chars(&objs, &dev_path) {
                break c;
            }
        }
        if Instant::now() > deadline {
            let msg = match connect_error {
                Some(e) => format!("Bluetooth connection failed: {e}"),
                None => "JBL GATT services not found (unsupported device or out of range)".to_string(),
            };
            set_error(shared, msg);
            return None;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    };

    let notify_proxy = match Proxy::new(
        conn,
        "org.bluez",
        chars.notify.as_str(),
        "org.bluez.GattCharacteristic1",
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            set_error(shared, format!("Notification setup error: {e}"));
            return None;
        }
    };

    // S'abonner aux PropertiesChanged AVANT StartNotify pour ne rien manquer.
    let rule = match MatchRule::builder()
        .msg_type(MsgType::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .and_then(|b| b.member("PropertiesChanged"))
        .and_then(|b| b.path(chars.notify.as_str()))
    {
        Ok(b) => b.build(),
        Err(e) => {
            set_error(shared, format!("D-Bus rule error: {e}"));
            return None;
        }
    };
    let mut stream = match MessageStream::for_match_rule(rule, conn, Some(128)).await {
        Ok(s) => s,
        Err(e) => {
            set_error(shared, format!("Notification listener error: {e}"));
            return None;
        }
    };

    if let Err(e) = notify_proxy.call_method("StartNotify", &()).await {
        let msg = e.to_string();
        if !msg.contains("InProgress") && !msg.contains("Already") {
            set_error(shared, format!("Failed to enable notifications: {msg}"));
            return None;
        }
    }

    let ev_tx_notify = ev_tx.clone();
    let notify_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = stream.next().await {
            let parsed = msg.body().deserialize::<(
                String,
                HashMap<String, OwnedValue>,
                Vec<String>,
            )>();
            if let Ok((iface, changed, _)) = parsed {
                if iface == "org.bluez.GattCharacteristic1" {
                    if let Some(v) = changed.get("Value") {
                        if let Ok(bytes) = Vec::<u8>::try_from(v.clone()) {
                            if ev_tx_notify.send(Event::Notify(bytes)).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        }
    });

    let write_char = match Proxy::new_owned(
        conn.clone(),
        "org.bluez",
        chars.write.clone(),
        "org.bluez.GattCharacteristic1",
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            notify_task.abort();
            set_error(shared, format!("Write interface error: {e}"));
            return None;
        }
    };

    let cs = ConnState {
        addr: addr.to_string(),
        write_char,
        notify_task,
    };

    if let Ok(mut s) = shared.lock() {
        s.connected_addr = Some(addr.to_string());
        s.state = DeviceState::default();
        s.status = "Connected".into();
        s.error = None;
    }

    // Requêtes initiales d'état
    let init: Vec<Vec<u8>> = vec![
        CMD_DEV_INFO_REQ.to_vec(),
        get_all_status(),
        get_battery(),
        get_safe_sound(),
        get_voice_aware(),
        get_smart_switch(),
        get_voice_prompt_status(),
        get_multi_lang(),
    ];
    for frame in init {
        let _ = write_bytes(&cs, &frame).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    Some(cs)
}

async fn handle_cmd(
    conn: &Connection,
    shared: &Arc<Mutex<Shared>>,
    _ev_tx: &UnboundedSender<Event>,
    cs: &mut Option<ConnState>,
    scan_until: &mut Option<Instant>,
    cmd: Cmd,
) {
    match cmd {
        Cmd::RefreshDevices => {
            let _ = start_scan(conn, shared, scan_until).await;
            refresh_devices(conn, shared).await;
        }
        // La connexion est gérée directement dans la boucle principale.
        Cmd::Connect(_) => {}
        Cmd::Disconnect => {
            if let Some(old) = cs.take() {
                old.notify_task.abort();
                disconnect_le(conn, &old.addr).await;
            }
            if let Ok(mut s) = shared.lock() {
                s.connected_addr = None;
                s.status = "Disconnected".into();
                s.state = DeviceState::default();
            }
        }
        Cmd::RefreshState => {
            if let Some(c) = cs.as_ref() {
                for frame in [
                    CMD_DEV_INFO_REQ.to_vec(),
                    get_all_status(),
                    get_battery(),
                    get_safe_sound(),
                    get_voice_aware(),
                    get_smart_switch(),
                    get_voice_prompt_status(),
                    get_multi_lang(),
                ] {
                    let _ = write_bytes(c, &frame).await;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
        Cmd::SetSafeSound(on) => {
            if let Some(c) = cs.as_ref() {
                let _ = send(c, &set_safe_sound(on), shared).await;
            }
        }
        Cmd::SetEqPreset(cmd_index) => {
            if let Some(c) = cs.as_ref() {
                if let Some(p) = eq_preset_by_cmd_index(cmd_index) {
                    let _ = send(c, &set_eq_preset(p), shared).await;
                }
            }
        }
        Cmd::SetSmartMode(idx) => {
            if let Some(c) = cs.as_ref() {
                if let Some(m) = SMART_MODES.get(idx) {
                    if send(c, &set_smart_switch(m.aac, m.sbc, m.latency, 0xFFFF), shared).await {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        let _ = write_bytes(c, &get_smart_switch()).await;
                    }
                }
            }
        }
        Cmd::SetVoiceAware(level) => {
            if let Some(c) = cs.as_ref() {
                if send(c, &set_voice_aware(level), shared).await {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    let _ = write_bytes(c, &get_voice_aware()).await;
                }
            }
        }
        Cmd::SetAutoOff(on, minutes) => {
            if let Some(c) = cs.as_ref() {
                if send(c, &set_auto_off(on, minutes), shared).await {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    let _ = write_bytes(c, &get_all_status()).await;
                }
            }
        }
        Cmd::SetVoicePromptLanguage(on) => {
            if let Some(c) = cs.as_ref() {
                if send(c, &set_voice_prompt_language(on), shared).await {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    let _ = write_bytes(c, &get_voice_prompt_status()).await;
                }
            }
        }
    }
}

async fn run(shared: Arc<Mutex<Shared>>, mut cmd_rx: UnboundedReceiver<Cmd>) -> zbus::Result<()> {
    let conn = match Connection::system().await {
        Ok(c) => c,
        Err(e) => {
            set_error(&shared, format!("Unable to connect to the system D-Bus: {e}"));
            return Err(e);
        }
    };

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<Event>();

    // Pont GUI -> événements internes
    let ev_tx_cmd = ev_tx.clone();
    tokio::spawn(async move {
        while let Some(c) = cmd_rx.recv().await {
            if ev_tx_cmd.send(Event::Cmd(c)).is_err() {
                break;
            }
        }
    });

    // Horloge pour le scan / la surveillance
    let ev_tx_tick = ev_tx.clone();
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_millis(500));
        loop {
            iv.tick().await;
            if ev_tx_tick.send(Event::Tick).is_err() {
                break;
            }
        }
    });

    let mut cs: Option<ConnState> = None;
    let mut scan_until: Option<Instant> = None;
    let mut last_refresh = Instant::now() - Duration::from_secs(10);

    // Scan initial
    let _ = start_scan(&conn, &shared, &mut scan_until).await;
    refresh_devices(&conn, &shared).await;

    while let Some(ev) = ev_rx.recv().await {
        match ev {
            Event::Notify(bytes) => {
                if cs.is_some() {
                    if let Ok(mut s) = shared.lock() {
                        parse_notify(&bytes, &mut s.state);
                    }
                }
            }
            Event::Tick => {
                let now = Instant::now();
                if let Some(end) = scan_until {
                    if now >= end {
                        let _ = stop_scan_if_running(&conn).await;
                        scan_until = None;
                        if let Ok(mut s) = shared.lock() {
                            s.scanning = false;
                        }
                    }
                }
                if now.duration_since(last_refresh) >= Duration::from_millis(700) {
                    last_refresh = now;
                    refresh_devices(&conn, &shared).await;
                    let devices_snapshot = shared.lock().map(|s| s.devices.clone()).unwrap_or_default();
                    // Vérifier que la connexion LE est toujours active
                    if let Some(c) = cs.as_ref() {
                        let still = devices_snapshot
                            .iter()
                            .any(|d| d.address.eq_ignore_ascii_case(&c.addr) && d.connected);
                        if !still {
                            if let Some(old) = cs.take() {
                                old.notify_task.abort();
                            }
                            if let Ok(mut s) = shared.lock() {
                                s.connected_addr = None;
                                s.status = "Device disconnected".into();
                            }
                        }
                    }
                }
            }
            Event::Cmd(cmd) => {
                match cmd {
                    Cmd::Connect(addr) => {
                        if let Some(old) = cs.take() {
                            old.notify_task.abort();
                            disconnect_le(&conn, &old.addr).await;
                        }
                        cs = do_connect(&conn, &shared, &ev_tx, &addr).await;
                        refresh_devices(&conn, &shared).await;
                    }
                    Cmd::Disconnect => {
                        if let Some(old) = cs.take() {
                            old.notify_task.abort();
                            disconnect_le(&conn, &old.addr).await;
                        }
                        if let Ok(mut s) = shared.lock() {
                            s.connected_addr = None;
                            s.status = "Disconnected".into();
                            s.state = DeviceState::default();
                        }
                        refresh_devices(&conn, &shared).await;
                    }
                    other => {
                        handle_cmd(&conn, &shared, &ev_tx, &mut cs, &mut scan_until, other).await;
                    }
                }
            }
        }
    }
    Ok(())
}
