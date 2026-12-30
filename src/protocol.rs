//! Protocole JBL "Harman U3 / Bes" (trames commençant par 0xAA).
//! Extrait par rétro-ingénierie de l'application Android JBL Headphones 5.38.2
//! (classe `Tune720BTControl`, `BesDeviceStatusControl`, `CmdGen`, `HandleParse`).

pub const CMD_DEV_INFO_REQ: [u8; 3] = [0xAA, 0x11, 0x00];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SmartInfo {
    pub aac: u16,
    pub sbc: u16,
    pub latency: u16,
    pub latency2: u16,
}

#[derive(Clone, Debug, Default)]
pub struct DeviceState {
    pub name: Option<String>,
    pub pid: Option<String>,
    pub firmware: Option<String>,
    pub mac: Option<String>,
    pub battery: Option<u8>,
    pub charging: bool,
    pub anc_on: bool,
    /// 0 = off, 1 = TalkThru, 2 = Ambient Aware
    pub ambient: u8,
    /// cmdIndex du preset EQ courant (0, 1, 2, 3, 8, 19, 20, ...)
    pub eq_preset: Option<u8>,
    pub auto_off_on: bool,
    pub auto_off_min: u32,
    pub safe_sound: bool,
    pub voice_aware_on: bool,
    pub voice_aware_level: u8,
    pub smart: Option<SmartInfo>,
    /// true = invites vocales complètes (LANGUAGE), false = tonalités seules (TONE)
    pub voice_prompt_language: Option<bool>,
    pub voice_prompt_lang: Option<(u8, String)>,
    /// incrémenté à chaque modification d'état
    pub rev: u64,
}

impl DeviceState {
    fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub name: &'static str,
    /// cmdIndex envoyé/renvoyé par l'appareil
    pub cmd_index: u8,
    /// catégorie utilisée dans la trame EQ (0xA2)
    pub category: u8,
    pub left_gain: f32,
    pub right_gain: f32,
    pub gain: [f32; 10],
}

/// Presets du JBL Tune 720BT (assets/eq/jbl_tune_720bt.json de l'APK).
pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Off",
        cmd_index: 0,
        category: 0,
        left_gain: 0.0,
        right_gain: 0.0,
        gain: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Studio",
        cmd_index: 20,
        category: 7,
        left_gain: 0.0,
        right_gain: 0.0,
        gain: [-2.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Bass",
        cmd_index: 3,
        category: 3,
        left_gain: 0.0,
        right_gain: 0.0,
        gain: [6.0, 3.0, 3.0, 2.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Club",
        cmd_index: 19,
        category: 6,
        left_gain: 0.0,
        right_gain: 0.0,
        gain: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
    },
    Preset {
        name: "Extreme Bass",
        cmd_index: 8,
        category: 9,
        left_gain: -8.0,
        right_gain: -8.0,
        gain: [4.0, 3.0, 5.0, 3.5, -1.0, 0.0, 0.0, 2.0, 2.0, 0.0],
    },
    Preset {
        name: "Vocal",
        cmd_index: 2,
        category: 2,
        left_gain: 0.0,
        right_gain: 0.0,
        gain: [-1.5, -3.0, -3.0, 1.0, 3.5, 3.5, 3.0, 1.5, 0.0, -1.5],
    },
    Preset {
        name: "Jazz",
        cmd_index: 1,
        category: 1,
        left_gain: 0.0,
        right_gain: 0.0,
        gain: [4.0, 2.0, 1.0, 2.5, -1.5, -1.5, 0.0, 1.0, 2.0, 4.0],
    },
];

pub const EQ_FREQS: [f32; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmartMode {
    pub name: &'static str,
    pub aac: u16,
    pub sbc: u16,
    pub latency: u16,
}

/// Modes "Smart Audio / Video" du Tune 720BT (product_list.json -> smartAudioVideo).
pub const SMART_MODES: &[SmartMode] = &[
    SmartMode { name: "Normal", aac: 197, sbc: 46, latency: 120 },
    SmartMode { name: "Audio", aac: 256, sbc: 46, latency: 120 },
    SmartMode { name: "Video", aac: 197, sbc: 46, latency: 90 },
];

pub const AUTO_OFF_MINUTES: &[u32] = &[15, 30, 60, 120, 180, 240];

pub fn eq_preset_by_cmd_index(idx: u8) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.cmd_index == idx)
}

pub fn eq_preset_index_by_cmd_index(idx: u8) -> Option<usize> {
    PRESETS.iter().position(|p| p.cmd_index == idx)
}

pub fn eq_preset_by_category(cat: u8) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.category == cat)
}

pub fn smart_mode_index(info: &SmartInfo) -> Option<usize> {
    SMART_MODES
        .iter()
        .position(|m| m.aac == info.aac && m.sbc == info.sbc && m.latency == info.latency)
}

// ---------------------------------------------------------------------------
// Construction des commandes
// ---------------------------------------------------------------------------

pub fn get_all_status() -> Vec<u8> {
    vec![0xAA, 0x21, 0x01, 0x30]
}

pub fn get_battery() -> Vec<u8> {
    vec![0xAA, 0x25, 0x01, 0x00]
}

pub fn get_safe_sound() -> Vec<u8> {
    vec![0xAA, 0xA5, 0x01, 0x01]
}

pub fn set_safe_sound(on: bool) -> Vec<u8> {
    vec![0xAA, 0xA5, 0x03, 0x00, 0x01, on as u8]
}

pub fn get_voice_aware() -> Vec<u8> {
    vec![0xAA, 0x98, 0x01, 0x01]
}

/// level: 0 = off, 1 = faible, 2 = moyen, 3 = élevé
pub fn set_voice_aware(level: u8) -> Vec<u8> {
    let level = level.min(3);
    vec![0xAA, 0x98, 0x03, 0x00, level, (level > 0) as u8]
}

pub fn get_smart_switch() -> Vec<u8> {
    vec![0xAA, 0x82, 0x00]
}

pub fn set_smart_switch(aac: u16, sbc: u16, latency: u16, latency2: u16) -> Vec<u8> {
    let mut v = vec![0xAA, 0x81, 0x08];
    v.extend_from_slice(&aac.to_le_bytes());
    v.extend_from_slice(&sbc.to_le_bytes());
    v.extend_from_slice(&latency.to_le_bytes());
    v.extend_from_slice(&latency2.to_le_bytes());
    v
}

pub fn get_voice_prompt_status() -> Vec<u8> {
    vec![0xAA, 0x93, 0x01, 0x04]
}

pub fn get_multi_lang() -> Vec<u8> {
    vec![0xAA, 0x93, 0x01, 0x01]
}

/// true: invites vocales (voix), false: tonalités uniquement
pub fn set_voice_prompt_language(on: bool) -> Vec<u8> {
    vec![0xAA, 0x93, 0x02, 0x03, on as u8]
}

/// Auto power off (format V2): [on, temps_lo, temps_hi, 0]
pub fn set_auto_off(on: bool, minutes: u16) -> Vec<u8> {
    let t = if on { minutes } else { 0 };
    let b = t.to_le_bytes();
    vec![0xAA, 0x33, 0x04, on as u8, b[0], b[1], 0x00]
}

/// Trame complète de réglage d'un preset EQ (commande 0xA2, 120 octets).
pub fn set_eq_preset(p: &Preset) -> Vec<u8> {
    let mut payload = Vec::with_capacity(116);
    payload.push(0x03); // sous-commande "set" avec Q x10
    payload.push(p.category);
    payload.extend_from_slice(&(-1.0f32).to_le_bytes()); // calibration
    payload.push(48); // sample rate (48 kHz)
    payload.extend_from_slice(&p.left_gain.to_le_bytes());
    payload.extend_from_slice(&p.right_gain.to_le_bytes());
    payload.push(10); // nombre de bandes
    for i in 0..10 {
        payload.push(1); // type de bande (peaking)
        payload.extend_from_slice(&p.gain[i].to_le_bytes());
        payload.extend_from_slice(&EQ_FREQS[i].to_le_bytes());
        payload.push(10); // Q = 1.0 * 10
    }
    let mut v = Vec::with_capacity(4 + payload.len());
    v.push(0xAA);
    v.push(0xA2);
    v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    v.extend_from_slice(&payload);
    v
}

// ---------------------------------------------------------------------------
// Analyse des notifications
// ---------------------------------------------------------------------------

/// Découpe et traite un (ou plusieurs) paquets reçus sur la caractéristique de notification.
pub fn parse_notify(buf: &[u8], st: &mut DeviceState) {
    let mut off = 0usize;
    while off + 3 <= buf.len() {
        if buf[off] != 0xAA {
            break;
        }
        let cmd = buf[off + 1];
        let (hdr, plen) = if cmd == 0xA2 {
            if off + 4 > buf.len() {
                break;
            }
            (4usize, u16::from_le_bytes([buf[off + 2], buf[off + 3]]) as usize)
        } else {
            (3usize, buf[off + 2] as usize)
        };
        if off + hdr + plen > buf.len() {
            break;
        }
        handle_frame(&buf[off..off + hdr + plen], st);
        off += hdr + plen;
    }
}

fn handle_frame(data: &[u8], st: &mut DeviceState) {
    if data.len() < 3 {
        return;
    }
    match data[1] {
        0x12 => parse_device_info(data, st),
        0x22 => parse_all_status(data, st),
        0x25 => parse_battery(data, st),
        0xA5 => parse_safe_sound(data, st),
        0x98 => parse_voice_aware(data, st),
        0x83 => parse_smart_switch(data, st),
        0x93 => parse_voice_prompt(data, st),
        0xA2 => parse_eq_response(data, st),
        _ => {}
    }
}

fn parse_device_info(d: &[u8], st: &mut DeviceState) {
    if d.len() >= 19 {
        let raw = &d[3..19];
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        let name = String::from_utf8_lossy(&raw[..end]).trim().to_string();
        if !name.is_empty() {
            st.name = Some(name);
        }
    }
    if d.len() >= 21 {
        st.pid = Some(format!("{:02X}{:02X}", d[20], d[19]));
    }
    if d.len() >= 23 {
        let b = d[22];
        st.charging = (b & 0x80) != 0;
        let lvl = b & 0x7F;
        if lvl <= 100 {
            st.battery = Some(lvl);
        }
    }
    if d.len() >= 29 {
        st.mac = Some(format!(
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            d[28], d[27], d[26], d[25], d[24], d[23]
        ));
    }
    if d.len() >= 32 {
        st.firmware = Some(format!("{}.{}.{}", d[29], d[30], d[31]));
    }
    st.touch();
}

fn parse_all_status(d: &[u8], st: &mut DeviceState) {
    if d.len() < 8 || d[3] != 0x30 {
        return;
    }
    st.anc_on = d[4] != 0;
    st.ambient = d[5];
    let legacy = d[6];
    st.auto_off_on = (legacy & 0x80) != 0;
    st.auto_off_min = (legacy & 0x7F) as u32;
    st.eq_preset = Some(d[7]);
    // Champs "V2" présents dans les réponses complètes (16 octets)
    if d.len() >= 16 && d[13] <= 1 {
        st.auto_off_on = d[13] == 1;
        st.auto_off_min = u16::from_le_bytes([d[14], d[15]]) as u32;
    }
    st.touch();
}

fn parse_battery(d: &[u8], st: &mut DeviceState) {
    if d.len() >= 8 && d[3] == 1 {
        // gauche = d[6], droite (= batterie maître) = d[7]
        let lvl = d[7];
        if lvl <= 100 {
            st.battery = Some(lvl);
        }
        st.charging = st.charging || d[5] != 0;
        st.touch();
    }
}

fn parse_safe_sound(d: &[u8], st: &mut DeviceState) {
    if d.len() >= 6 && d[2] as usize == d.len() - 3 {
        st.safe_sound = d[5] == 1;
        st.touch();
    }
}

fn parse_voice_aware(d: &[u8], st: &mut DeviceState) {
    if d.len() >= 6 && d[2] as usize == d.len() - 3 {
        st.voice_aware_level = d[4];
        st.voice_aware_on = d[5] != 0;
        st.touch();
    }
}

fn parse_smart_switch(d: &[u8], st: &mut DeviceState) {
    if d.len() >= 11 && d[2] as usize == d.len() - 3 {
        st.smart = Some(SmartInfo {
            aac: u16::from_le_bytes([d[3], d[4]]),
            sbc: u16::from_le_bytes([d[5], d[6]]),
            latency: u16::from_le_bytes([d[7], d[8]]),
            latency2: u16::from_le_bytes([d[9], d[10]]),
        });
        st.touch();
    }
}

fn parse_voice_prompt(d: &[u8], st: &mut DeviceState) {
    if d.len() < 4 || d[2] as usize != d.len() - 3 {
        return;
    }
    match d[3] {
        2 => {
            if d.len() >= 8 {
                st.voice_prompt_lang = Some((
                    d[4],
                    format!("{}.{}.{}", d[5], d[6], d[7]),
                ));
                st.touch();
            }
        }
        5 => {
            st.voice_prompt_language = Some(d[4] == 1);
            st.touch();
        }
        _ => {}
    }
}

fn parse_eq_response(d: &[u8], st: &mut DeviceState) {
    if d.len() < 6 {
        return;
    }
    let category = d[5];
    if let Some(p) = eq_preset_by_category(category) {
        st.eq_preset = Some(p.cmd_index);
        st.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_status_real_capture() {
        // capture réelle : aa 22 0d 30 00 00 9e 03 00 01 00 00 00 01 1e 00
        let frame = hex("aa220d3000009e030001000000011e00");
        let mut st = DeviceState::default();
        parse_notify(&frame, &mut st);
        assert!(!st.anc_on);
        assert_eq!(st.ambient, 0);
        assert_eq!(st.eq_preset, Some(3));
        assert!(st.auto_off_on);
        assert_eq!(st.auto_off_min, 30);
    }

    #[test]
    fn parse_device_info_real_capture() {
        let frame = hex("aa12254a424c2054554e4537323042542d4c45b420003cb7157c52d384020900ffffffffffff0007");
        let mut st = DeviceState::default();
        parse_notify(&frame, &mut st);
        assert_eq!(st.name.as_deref(), Some("JBL TUNE720BT-LE"));
        assert_eq!(st.pid.as_deref(), Some("20B4"));
        assert_eq!(st.battery, Some(60));
        assert_eq!(st.mac.as_deref(), Some("84:D3:52:7C:15:B7"));
        assert_eq!(st.firmware.as_deref(), Some("2.9.0"));
    }

    #[test]
    fn parse_safe_sound_voice_aware_smart() {
        let mut st = DeviceState::default();
        parse_notify(&hex("aaa503020101"), &mut st);
        assert!(st.safe_sound);
        parse_notify(&hex("aa9803020201"), &mut st);
        assert!(st.voice_aware_on);
        assert_eq!(st.voice_aware_level, 2);
        parse_notify(&hex("aa8308c5002e005a00ffff"), &mut st);
        let s = st.smart.unwrap();
        assert_eq!((s.aac, s.sbc, s.latency, s.latency2), (197, 46, 90, 65535));
    }

    #[test]
    fn eq_frame_is_120_bytes() {
        let frame = set_eq_preset(&PRESETS[2]);
        assert_eq!(frame.len(), 120);
        assert_eq!(&frame[..4], &[0xAA, 0xA2, 0x74, 0x00]);
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
