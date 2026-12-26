use crate::resources::Files;
use web_page::Error;

pub const PATH: &str = "/FileAPI/file/resources/echo-content-escaped.py";
const MAX_BODY: usize = 1 << 20;

pub fn echo(files: &mut Files, body: &[u8]) -> Result<String, Error> {
    if body.len() > MAX_BODY { return Err(Error::Failed("form body limit")); }
    files.charge(body.len())?;
    let mut text = String::with_capacity(body.len());
    for chunk in body.chunks(4096) {
        crate::checkpoint()?;
        for &byte in chunk {
            match byte {
                // WPT restores CRLF after escaping, including a literal \x0d suffix.
                b'\n' if text.ends_with("\\x0d") => {
                    text.truncate(text.len() - 4);
                    text.push_str("\r\n");
                }
                b'\\' => text.push_str("\\\\"),
                0x20..=0x7e => text.push(char::from(byte)),
                _ => {
                    const HEX: &[u8; 16] = b"0123456789abcdef";
                    text.push_str("\\x");
                    text.push(char::from(HEX[usize::from(byte >> 4)]));
                    text.push(char::from(HEX[usize::from(byte & 15)]));
                }
            }
        }
    }
    crate::checkpoint()?;
    files.charge(text.len())?;
    Ok(text)
}
