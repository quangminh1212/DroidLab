//! The QR pairing payload and its terminal rendering.

use qrcode::render::unicode::Dense1x2;
use qrcode::QrCode;

/// Everything the phone needs, and what we must recognise afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrPairing {
    /// mDNS service name the phone will advertise. Unique per attempt.
    pub name: String,
    pub password: String,
}

const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789"; // no look-alikes

fn random_string(len: usize) -> String {
    let limit = 256 - (256 % ALPHABET.len()); // rejection sampling keeps it uniform
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 32];
    while out.len() < len {
        getrandom::getrandom(&mut buf).expect("OS randomness unavailable");
        for &b in &buf {
            if (b as usize) < limit && out.len() < len {
                out.push(ALPHABET[b as usize % ALPHABET.len()] as char);
            }
        }
    }
    out
}

impl QrPairing {
    pub fn generate() -> Self {
        Self {
            name: format!("droidlab-{}", random_string(6)),
            password: random_string(12),
        }
    }

    /// `WIFI:T:ADB;S:<name>;P:<password>;;`, the format Android's own scanner accepts.
    pub fn payload(&self) -> String {
        format!(
            "WIFI:T:ADB;S:{};P:{};;",
            escape(&self.name),
            escape(&self.password)
        )
    }

    /// The QR code as a square module matrix (`true` = dark), row-major, with no quiet zone.
    /// For UIs that draw the code themselves.
    pub fn matrix(&self) -> (usize, Vec<bool>) {
        let code = QrCode::new(self.payload().as_bytes()).expect("payload fits a QR code");
        let dark = code
            .to_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect();
        (code.width(), dark)
    }

    pub fn render(&self) -> String {
        let code = QrCode::new(self.payload().as_bytes()).expect("payload fits a QR code");
        code.render::<Dense1x2>().quiet_zone(true).build()
    }
}

/// A QR module matrix for any text (`true` = dark), with no quiet zone.
pub fn matrix_of(text: &str) -> Result<(usize, Vec<bool>), String> {
    let code = QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    let dark = code
        .to_colors()
        .into_iter()
        .map(|c| c == qrcode::Color::Dark)
        .collect();
    Ok((code.width(), dark))
}

fn escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                vec!['\\', c]
            } else {
                vec![c]
            }
        })
        .collect()
}
