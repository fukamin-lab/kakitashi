// SPDX-License-Identifier: Apache-2.0
//! Offline fixture authoring tool, compiled separately with qrcode 0.14.1.
//! See docs/qr-design.md. Neither regeneration nor qrcode is needed by cargo test.
use qrcode::{Color, EcLevel, QrCode, Version, bits::Bits};

fn append(output: &mut Vec<u8>, code: QrCode) {
    // One width byte, followed by row-major modules, MSB first (white padding).
    output.push(code.width().try_into().unwrap());
    for chunk in code.to_colors().chunks(8) {
        let mut byte = 0;
        for (i, &color) in chunk.iter().enumerate() {
            if color == Color::Dark {
                byte |= 0x80 >> i;
            }
        }
        output.push(byte);
    }
}

fn main() {
    let mut output = Vec::new();
    for v in 1..=40 {
        for (ec, level) in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H]
            .into_iter()
            .enumerate()
        {
            let code =
                QrCode::with_version(format!("T{v}-{ec}"), Version::Normal(v), level).unwrap();
            append(&mut output, code);
        }
    }
    let max = [b'x'; 2953];
    for bytes in [
        "日本語\n2行目".as_bytes(),
        &[0x93, 0xfa, 0x96, 0x7b],
        &[],
        &[0, 1, 2],
        &max,
    ] {
        append(
            &mut output,
            QrCode::with_error_correction_level(bytes, EcLevel::L).unwrap(),
        );
    }
    for kanji in [true, false] {
        let mut bits = Bits::new(Version::Normal(2));
        let bytes = [0x93, 0xfa, 0x96, 0x7b];
        if kanji {
            bits.push_kanji_data(&bytes).unwrap();
        } else {
            bits.push_byte_data(&bytes).unwrap();
        }
        bits.push_terminator(EcLevel::M).unwrap();
        append(&mut output, QrCode::with_bits(bits, EcLevel::M).unwrap());
    }
    std::fs::write("crates/features/src/qr/modules.bits", output).unwrap();
}
