//! Heart Rate Measurement characteristic (0x2A37) of the Bluetooth Heart Rate Service.

const FLAG_BPM_U16: u8 = 1 << 0;
const FLAG_CONTACT_DETECTED: u8 = 1 << 1;
const FLAG_CONTACT_SUPPORTED: u8 = 1 << 2;
const FLAG_ENERGY: u8 = 1 << 3;
const FLAG_RR: u8 = 1 << 4;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Measurement {
    pub bpm: u16,
    /// `None` when the sensor does not report skin contact.
    pub contact: Option<bool>,
    pub energy_kj: Option<u16>,
    /// Intervals between beats in milliseconds, oldest first.
    pub rr_ms: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Truncated;

/// Decodes one notification. Trailing bytes that do not form a whole RR interval are ignored.
pub fn parse(data: &[u8]) -> Result<Measurement, Truncated> {
    let mut bytes = data.iter().copied();
    let flags = bytes.next().ok_or(Truncated)?;
    let u16_le = |bytes: &mut dyn Iterator<Item = u8>| -> Option<u16> {
        Some(u16::from_le_bytes([bytes.next()?, bytes.next()?]))
    };

    let bpm = if flags & FLAG_BPM_U16 != 0 {
        u16_le(&mut bytes).ok_or(Truncated)?
    } else {
        bytes.next().ok_or(Truncated)?.into()
    };
    let contact =
        (flags & FLAG_CONTACT_SUPPORTED != 0).then_some(flags & FLAG_CONTACT_DETECTED != 0);
    let energy_kj = if flags & FLAG_ENERGY != 0 {
        Some(u16_le(&mut bytes).ok_or(Truncated)?)
    } else {
        None
    };
    let mut rr_ms = Vec::new();
    if flags & FLAG_RR != 0 {
        while let Some(raw) = u16_le(&mut bytes) {
            // The unit is 1/1024 s.
            rr_ms.push(((u32::from(raw) * 1000 + 512) / 1024) as u16);
        }
    }
    Ok(Measurement {
        bpm,
        contact,
        energy_kj,
        rr_ms,
    })
}

/// Encodes a packet the way a sensor would. Used by the simulator and by tests.
pub fn encode(m: &Measurement) -> Vec<u8> {
    let mut flags = 0;
    let mut body = Vec::new();
    match u8::try_from(m.bpm) {
        Ok(bpm) => body.push(bpm),
        Err(_) => {
            flags |= FLAG_BPM_U16;
            body.extend(m.bpm.to_le_bytes());
        }
    }
    if let Some(contact) = m.contact {
        flags |= FLAG_CONTACT_SUPPORTED;
        if contact {
            flags |= FLAG_CONTACT_DETECTED;
        }
    }
    if let Some(energy) = m.energy_kj {
        flags |= FLAG_ENERGY;
        body.extend(energy.to_le_bytes());
    }
    if !m.rr_ms.is_empty() {
        flags |= FLAG_RR;
        for ms in &m.rr_ms {
            let raw = (u32::from(*ms) * 1024 + 500) / 1000;
            body.extend((raw.min(u16::MAX.into()) as u16).to_le_bytes());
        }
    }
    body.insert(0, flags);
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_bit_without_extras() {
        let m = parse(&[0x00, 72]).unwrap();
        assert_eq!(m.bpm, 72);
        assert_eq!(m.contact, None);
        assert_eq!(m.energy_kj, None);
        assert!(m.rr_ms.is_empty());
    }

    #[test]
    fn sixteen_bit() {
        assert_eq!(parse(&[0x01, 0x2C, 0x01]).unwrap().bpm, 300);
        assert_eq!(parse(&[0x01, 72, 0]).unwrap().bpm, 72);
    }

    #[test]
    fn contact_bits() {
        assert_eq!(parse(&[0b010, 72]).unwrap().contact, None);
        assert_eq!(parse(&[0b100, 72]).unwrap().contact, Some(false));
        assert_eq!(parse(&[0b110, 72]).unwrap().contact, Some(true));
    }

    #[test]
    fn rr_intervals_in_order() {
        let m = parse(&[0x10, 60, 0x00, 0x04, 0x00, 0x02]).unwrap();
        assert_eq!(m.rr_ms, [1000, 500]);
    }

    #[test]
    fn everything_at_once() {
        let m = parse(&[0x1F, 0x2C, 0x01, 0x34, 0x12, 0x00, 0x04, 0x00, 0x02]).unwrap();
        assert_eq!(
            m,
            Measurement {
                bpm: 300,
                contact: Some(true),
                energy_kj: Some(0x1234),
                rr_ms: vec![1000, 500],
            }
        );
    }

    #[test]
    fn energy_does_not_shift_rr() {
        let m = parse(&[0x18, 60, 0xFF, 0xFF, 0x00, 0x04]).unwrap();
        assert_eq!((m.energy_kj, m.rr_ms), (Some(0xFFFF), vec![1000]));
    }

    #[test]
    fn short_packets_are_errors() {
        for data in [&[][..], &[0x00], &[0x01, 72], &[0x08, 72], &[0x08, 72, 1]] {
            assert_eq!(parse(data), Err(Truncated), "{data:?}");
        }
    }

    #[test]
    fn odd_trailing_byte_is_ignored() {
        assert_eq!(parse(&[0x10, 60, 0x00, 0x04, 0x07]).unwrap().rr_ms, [1000]);
        assert!(parse(&[0x10, 60]).unwrap().rr_ms.is_empty());
    }

    #[test]
    fn largest_rr_does_not_overflow() {
        assert_eq!(parse(&[0x10, 60, 0xFF, 0xFF]).unwrap().rr_ms, [63999]);
    }

    #[test]
    fn encode_round_trips() {
        for bpm in [0, 60, 255, 256, 300] {
            for contact in [None, Some(false), Some(true)] {
                let m = Measurement {
                    bpm,
                    contact,
                    energy_kj: None,
                    rr_ms: vec![1000, 813, 400],
                };
                assert_eq!(parse(&encode(&m)).unwrap(), m);
            }
        }
    }
}
