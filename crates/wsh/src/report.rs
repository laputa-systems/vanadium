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

enum Event<'a> {
    Begin(usize),
    Case { status: u8, name: &'a [u16] },
    Done(u8),
}

impl<'a> Event<'a> {
    fn decode(label: &str, number: u32, text: &'a [u16]) -> Result<Self, Error> {
        match (label, number, text) {
            ("begin", 0..=100_000, []) => Ok(Self::Begin(number as usize)),
            ("case", 0..=4, name) => Ok(Self::Case { status: number as u8, name }),
            ("done", 0..=3, []) => Ok(Self::Done(number as u8)),
            _ => Err(INVALID),
        }
    }
}

impl Report {
    pub fn inject(&mut self) {
        if matches!(self, Self::Missing) { *self = Self::Ready; }
    }

    pub fn receive(&mut self, label: &str, number: u32, text: &[u16]) -> Result<(), Error> {
        match (Event::decode(label, number, text)?, &mut *self) {
            (Event::Begin(count), Self::Ready) => {
                *self = Self::Collecting { count, names: HashSet::new(), bytes: Vec::new() };
            }
            (Event::Case { status, name }, Self::Collecting { count, names, bytes }) if names.len() < *count => {
                let length = name.len().saturating_mul(4).saturating_add(8);
                if length > MAX_OUTPUT.saturating_sub(bytes.len()) || !names.insert(name.to_vec()) {
                    return Err(INVALID);
                }
                write!(bytes, "case\t{status}\t").map_err(|_| INVALID)?;
                for chunk in name.chunks(1024) {
                    crate::checkpoint()?;
                    for unit in chunk { write!(bytes, "{unit:04x}").map_err(|_| INVALID)?; }
                }
                bytes.push(b'\n');
            }
            (Event::Done(status), Self::Collecting { count, names, bytes }) if names.len() == *count => {
                writeln!(bytes, "done\t{status}").map_err(|_| INVALID)?;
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
