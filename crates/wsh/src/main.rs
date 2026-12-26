//! Local single-document embedder. See docs/page-shell.md for the wire format.

mod report;
mod resources;

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::ExitCode;
use web_page::{Answer, Document, Error, Host, Request, Resource, Source, Viewport};

const VIEWPORT: Viewport = Viewport { width: 800, height: 600, scale: 1 };
const PIXEL_BYTES: usize = VIEWPORT.width as usize * VIEWPORT.height as usize * 4;
const MAX_OUTPUT: usize = 8 << 20;

struct Options {
    root: PathBuf,
    document: String,
    request: Request,
}

impl Options {
    fn parse(args: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let (mut root, mut document, mut request) = (None, None, None);
        for arg in args {
            if let Some(dir) = arg.as_bytes().strip_prefix(b"--root=") {
                if dir.is_empty() || root.is_some() { return None; }
                root = Some(PathBuf::from(OsStr::from_bytes(dir)));
                continue;
            }
            let (flag, value) = arg.to_str()?.split_once('=')?;
            if value.is_empty() { return None; }
            match flag {
                "--document" if document.is_none() => document = Some(resources::document(value)?),
                "--dump" if request.is_none() => request = Some(match value {
                    "dom" => Request::Dom,
                    "layout" => Request::Layout,
                    "pixels" => Request::Pixels,
                    "tests" => Request::Run,
                    _ => return None,
                }),
                _ => return None,
            }
        }
        Some(Self { root: root?, document: document?, request: request? })
    }
}

struct Shell {
    files: resources::Files,
    request: Request,
    report: report::Report,
    output: Option<Vec<u8>>,
    failure: Option<Error>,
}

impl Shell {
    fn evaluate(options: Options, run: impl FnOnce(Document<'_>, &mut Self) -> Result<(), Error>) -> Result<Vec<u8>, Error> {
        let mut files = resources::Files::open(&options.root)?;
        files.request()?;
        let bytes = files.read(&options.document)?;
        let document = Document { path: &options.document, bytes: &bytes, viewport: VIEWPORT, request: options.request };
        let mut shell = Self {
            files, request: options.request, report: report::Report::default(),
            output: None, failure: None,
        };
        let result = run(document, &mut shell);
        if let Some(error) = shell.failure { return Err(error); }
        result?;
        shell.output.ok_or(Error::Failed("missing page answer"))
    }

    fn accept<T>(&mut self, action: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        if let Some(error) = &self.failure { return Err(error.clone()); }
        let result = if self.output.is_some() { Err(Error::Failed("page already completed")) }
            else { action(self) };
        if let Err(error) = &result { self.failure = Some(error.clone()); }
        result
    }

    fn serialize(&mut self, answer: Answer<'_>) -> Result<Vec<u8>, Error> {
        match (self.request, answer) {
            (Request::Dom, Answer::Dom(text)) if text.len() <= MAX_OUTPUT => Ok(text.as_bytes().to_vec()),
            (Request::Layout, Answer::Layout(boxes)) => {
                let mut bytes = Vec::new();
                for b in boxes {
                    if ![b.x, b.y, b.width, b.height].into_iter().all(f64::is_finite)
                        || b.width < 0. || b.height < 0. {
                        return Err(Error::Failed("invalid box geometry"));
                    }
                    writeln!(bytes, "{}\t{}\t{}\t{}\t{}", b.node, b.x, b.y, b.width, b.height)
                        .map_err(|_| Error::Failed("layout serialization failed"))?;
                    if bytes.len() > MAX_OUTPUT { return Err(Error::Failed("layout output limit")); }
                }
                Ok(bytes)
            }
            (Request::Pixels, Answer::Pixels(bytes)) if bytes.len() == PIXEL_BYTES => Ok(bytes.to_vec()),
            (Request::Run, Answer::Completed) => self.report.finish(),
            _ => Err(Error::Failed("invalid page answer")),
        }
    }
}

impl Host for Shell {
    type Bytes = Vec<u8>;

    fn load(&mut self, base: &str, reference: &str) -> Result<Resource<Vec<u8>>, Error> {
        self.accept(|host| {
            host.files.request()?;
            let path = resources::resolve(base, reference)?;
            let source = if host.request == Request::Run && path == report::PATH {
                host.report.inject();
                Source::HostScript(report::SCRIPT)
            } else { Source::Bytes(host.files.read(&path)?) };
            Ok(Resource { path, source })
        })
    }

    fn publish(&mut self, label: &str, number: u32, text: &[u16]) -> Result<(), Error> {
        self.accept(|host| host.report.receive(label, number, text))
    }

    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error> {
        self.accept(|host| {
            host.output = Some(host.serialize(answer)?);
            Ok(())
        })
    }
}

fn command(args: impl IntoIterator<Item = OsString>, run: impl FnOnce(Document<'_>, &mut Shell) -> Result<(), Error>,
           mut stdout: impl Write, mut stderr: impl Write) -> u8 {
    let Some(options) = Options::parse(args) else {
        let _ = writeln!(stderr, "wsh: usage: wsh --root=DIR --document=PATH --dump=dom|layout|pixels|tests");
        return 2;
    };
    match Shell::evaluate(options, run) {
        Ok(output) => {
            if let Err(error) = stdout.write_all(&output).and_then(|()| stdout.flush()) {
                let _ = writeln!(stderr, "wsh: output failed: {error}");
                return 1;
            }
            0
        }
        Err(error) => {
            let _ = writeln!(stderr, "wsh: {error}");
            if matches!(error, Error::Unsupported(_)) { 3 } else { 1 }
        }
    }
}

fn main() -> ExitCode {
    ExitCode::from(command(std::env::args_os().skip(1), web_page::run, io::stdout().lock(), io::stderr().lock()))
}

#[cfg(test)]
mod tests;
