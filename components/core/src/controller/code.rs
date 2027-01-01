use crate::controller::{Room, RoomKind};
use crate::logging;
use rand::TryRng;
use rand::rngs::SysRng;
use std::str::FromStr;

impl Room {
    pub fn random() -> Self {
        const MAX: u128 = 34u128.pow(16).div_floor(7) - 1;
        const BITS: usize = (u128::BITS - MAX.leading_zeros()) as usize;
        const BYTES: usize = BITS.div_ceil(8);

        let value = loop {
            let mut bytes = [0u8; 16];
            if let Err(e) = SysRng.try_fill_bytes(&mut bytes[0..BYTES]) {
                logging!("Room", "Cannot access hardware random generator: {}.", e);
                let _: Result<(), !> = rand::rng().try_fill_bytes(&mut bytes[0..BYTES]);
            }
            bytes[BYTES - 1] &= (1 << (BITS % 8)) - 1;

            let value = u128::from_le_bytes(bytes);
            if value < MAX {
                break value * 7;
            }
        };

        let (code, network_name, network_secret) = from_value(value);

        Room {
            code,
            network_name,
            network_secret,
            kind: RoomKind::Scaffolding,
        }
    }
}

pub struct ParsingError(());

impl FromStr for Room {
    type Err = ParsingError;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        let code: Vec<char> = code.chars().collect();
        if code.len() < "U/XXXX-XXXX-XXXX-XXXX".len() {
            return Err(ParsingError(()));
        }

        let value: u128 = 'value: {
            'parse_segment: for code in code.windows("U/XXXX-XXXX-XXXX-XXXX".len()) {
                if code[0] != 'U' || code[1] != '/' {
                    continue 'parse_segment;
                }

                let code = &code[2..];
                let mut value: u128 = 0;
                for i in (0.."XXXX-XXXX-XXXX-XXXX".len()).rev() {
                    if i == 4 || i == 9 || i == 14 {
                        if code[i] != '-' {
                            continue 'parse_segment;
                        }
                    } else {
                        match lookup_char(code[i]) {
                            Some(v) => value = value * 34 + v as u128,
                            None => continue 'parse_segment,
                        }
                    }
                }
                if value.is_multiple_of(7) {
                    break 'value value;
                }
            }
            return Err(ParsingError(()));
        };

        let (code, network_name, network_secret) = from_value(value);

        Ok(Room {
            code,
            network_name,
            network_secret,
            kind: RoomKind::Scaffolding,
        })
    }
}

const CHARS: &[u8] = "0123456789ABCDEFGHJKLMNPQRSTUVWXYZ".as_bytes();

fn lookup_char(char: char) -> Option<usize> {
    let char = match char {
        'I' => '1',
        'O' => '0',
        _ => char,
    } as u8;

    CHARS.iter().position(|c| char == *c)
}

fn from_value(value: u128) -> (String, String, String) {
    let mut code = String::with_capacity("U/XXXX-XXXX-XXXX-XXXX".len());
    code.push_str("U/");
    let mut network_name = String::with_capacity("scaffolding-mc-XXXX-XXXX".len());
    network_name.push_str("scaffolding-mc-");
    let mut network_secret = String::with_capacity("XXXX-XXXX".len());

    let mut value = value;
    for i in 0..16 {
        let v = CHARS[(value % 34) as usize] as char;
        value /= 34;

        if i == 4 || i == 8 || i == 12 {
            code.push('-');
        }
        code.push(v);

        if i < 8 {
            if i == 4 {
                network_name.push('-');
            }
            network_name.push(v);
        } else {
            if i == 12 {
                network_secret.push('-');
            }
            network_secret.push(v);
        }
    }

    assert_eq!(value, 0);
    assert_eq!(code.len(), "U/XXXX-XXXX-XXXX-XXXX".len());
    assert_eq!(network_name.len(), "scaffolding-mc-XXXX-XXXX".len());
    assert_eq!(network_secret.len(), "XXXX-XXXX".len());

    (code, network_name, network_secret)
}