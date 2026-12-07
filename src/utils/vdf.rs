use anyhow::{Context, Result, bail};

/// @agent claude-opus-5-5
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Map(Vec<(String, Value)>),
    Text(String),
    Int(u32),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Map(entries) => entries.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        match self {
            Self::Map(entries) => entries.iter_mut().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }
}

/// @agent claude-opus-5-5
pub fn parse(bytes: &[u8]) -> Result<Value> {
    let mut rest = bytes;
    let value = parse_map(&mut rest)?;
    Ok(value)
}

/// @agent claude-opus-5-5
fn parse_map(rest: &mut &[u8]) -> Result<Value> {
    let mut entries = Vec::new();
    loop {
        let (&kind, tail) = rest.split_first().context("binary VDF ends early")?;
        *rest = tail;
        if kind == 0x08 {
            return Ok(Value::Map(entries));
        }
        let name = parse_text(rest)?;
        let value = match kind {
            0x00 => parse_map(rest)?,
            0x01 => Value::Text(parse_text(rest)?),
            0x02 => {
                let (int, tail) = rest.split_first_chunk::<4>().context("binary VDF ends early")?;
                *rest = tail;
                Value::Int(u32::from_le_bytes(*int))
            }
            other => bail!("binary VDF has an unknown field type {other:#x}"),
        };
        entries.push((name, value));
    }
}

/// @agent claude-opus-5-5
fn parse_text(rest: &mut &[u8]) -> Result<String> {
    let end = rest.iter().position(|&byte| byte == 0).context("binary VDF ends early")?;
    let text = String::from_utf8_lossy(&rest[..end]).into_owned();
    *rest = &rest[end + 1..];
    Ok(text)
}

/// @agent claude-opus-5-5
pub fn write(value: &Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Value::Map(entries) = value {
        write_entries(entries, &mut bytes);
    }
    bytes
}

/// @agent claude-opus-5-5
fn write_entries(entries: &[(String, Value)], bytes: &mut Vec<u8>) {
    for (name, value) in entries {
        bytes.push(match value {
            Value::Map(_) => 0x00,
            Value::Text(_) => 0x01,
            Value::Int(_) => 0x02,
        });
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        match value {
            Value::Map(inner) => write_entries(inner, bytes),
            Value::Text(text) => {
                bytes.extend_from_slice(text.as_bytes());
                bytes.push(0);
            }
            Value::Int(int) => bytes.extend_from_slice(&int.to_le_bytes()),
        }
    }
    bytes.push(0x08);
}

#[cfg(test)]
mod tests {
    use super::{Value, parse, write};

    #[test]
    fn shortcuts_round_trip() {
        let shortcuts = Value::Map(vec![(
            "shortcuts".to_owned(),
            Value::Map(vec![(
                "0".to_owned(),
                Value::Map(vec![
                    ("appid".to_owned(), Value::Int(0x8000_1234)),
                    ("AppName".to_owned(), Value::Text("Beat Saber".to_owned())),
                    ("tags".to_owned(), Value::Map(Vec::new())),
                ]),
            )]),
        )]);
        let bytes = write(&shortcuts);
        assert_eq!(bytes.last(), Some(&0x08));
        assert_eq!(parse(&bytes).unwrap(), shortcuts);
    }
}
