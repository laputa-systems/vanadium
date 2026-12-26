use std::collections::HashSet;
use std::io::Write;
use web_page::Error;

use crate::MAX_OUTPUT;

pub const PATH: &str = "/resources/testharnessreport.js";
pub const SCRIPT: &str = r#"setup({output: false});
add_completion_callback(function(tests, harness) {
    publish("begin", tests.length, "");
    for (let i = 0; i < tests.length; ++i) {
        publish("case", tests[i].status, tests[i].name);
    }
    publish("done", harness.status, "");
});"#;

#[derive(Default)]
pub enum Report {
    #[default]
    Missing,
    Ready,
    Collecting { count: usize, names: HashSet<Vec<u16>>, bytes: Vec<u8> },
    Done(Vec<u8>),
}

const INVALID: Error = Error::Failed("invalid test report");

impl Report {
    pub fn inject(&mut self) {
        if matches!(self, Self::Missing) { *self = Self::Ready; }
    }

    pub fn receive(&mut self, label: &str, number: u32, text: &[u16]) -> Result<(), Error> {
        match (label, &mut *self) {
            ("begin", Self::Ready) if text.is_empty() && number <= 100_000 => {
                *self = Self::Collecting { count: number as usize, names: HashSet::new(), bytes: Vec::new() };
            }
            ("case", Self::Collecting { count, names, bytes }) if number <= 4 && names.len() < *count => {
                let length = text.len().saturating_mul(4).saturating_add(8);
                if length > MAX_OUTPUT.saturating_sub(bytes.len()) || !names.insert(text.to_vec()) {
                    return Err(INVALID);
                }
                write!(bytes, "case\t{number}\t").map_err(|_| INVALID)?;
                for unit in text { write!(bytes, "{unit:04x}").map_err(|_| INVALID)?; }
                bytes.push(b'\n');
            }
            ("done", Self::Collecting { count, names, bytes })
                if number <= 3 && text.is_empty() && names.len() == *count => {
                writeln!(bytes, "done\t{number}").map_err(|_| INVALID)?;
                if bytes.len() > MAX_OUTPUT { return Err(INVALID); }
                *self = Self::Done(std::mem::take(bytes));
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, Error> {
        match std::mem::take(self) {
            Self::Done(bytes) => Ok(bytes),
            _ => Err(Error::Failed("missing or incomplete test report")),
        }
    }
}
