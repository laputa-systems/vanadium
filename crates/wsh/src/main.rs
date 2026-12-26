//! Local single-document embedder. See docs/page-shell.md for the wire format.

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("wsh requires x86-64 Linux with O_PATH, O_NOFOLLOW and /proc/self/fd");

mod cli;
mod form;
mod report;
mod resources;

use cli::{Action, Options};
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;
use web_page::{Answer, Destination, Document, Error, FormResponse, Host, Request, Resource, Source, Viewport};

const VIEWPORT: Viewport = Viewport { width: 800, height: 600, scale: 1 };
const PIXEL_BYTES: usize = VIEWPORT.width as usize * VIEWPORT.height as usize * 4;
const MAX_OUTPUT: usize = 8 << 20;

fn checkpoint() -> Result<(), Error> {
    if shell_interrupt::interrupted() { Err(Error::Interrupted) } else { Ok(()) }
}

struct Shell {
    files: resources::Files,
    font: Option<std::path::PathBuf>,
    request: Request,
    report: report::Report,
    output: Option<Vec<u8>>,
    failure: Option<Error>,
}

impl Shell {
    fn evaluate(options: Options, run: impl FnOnce(Document<'_>, &mut Self) -> Result<(), Error>) -> Result<Vec<u8>, Error> {
        checkpoint()?;
        let mut files = resources::Files::open(&options.root)?;
        files.request()?;
        let bytes = files.read(&options.document)?;
        let document = Document { path: &options.document, bytes: &bytes, viewport: VIEWPORT, request: options.request };
        let mut shell = Self {
            files, font: options.font, request: options.request, report: report::Report::default(),
            output: None, failure: None,
        };
        checkpoint()?;
        let result = run(document, &mut shell);
        checkpoint()?;
        if let Some(error) = shell.failure { return Err(error); }
        result?;
        shell.output.ok_or(Error::Failed("missing page answer"))
    }

    fn accept<T>(&mut self, action: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        checkpoint()?;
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
                    checkpoint()?;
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

    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Vec<u8>>, Error> {
        self.accept(|host| {
            host.files.request()?;
            if let Some((scheme, data)) = reference.split_once(':')
                && scheme.eq_ignore_ascii_case("data") {
                if !data.split('#').next().is_some_and(|body| body.contains(',')) {
                    return Err(Error::Failed("invalid data URL"));
                }
                return Err(Error::Unsupported("data URL"));
            }
            let path = resources::resolve(base, reference)?;
            if path == form::PATH { return Err(Error::Unavailable(path)); }
            let source = if host.request == Request::Run && destination == Destination::ClassicScript
                && path == report::PATH {
                host.report.inject();
                Source::HostScript(report::SCRIPT)
            } else { Source::Bytes(host.files.read(&path)?) };
            Ok(Resource { path, source })
        })
    }

    fn submit_form(&mut self, base: &str, action: &str, body: &[u8]) -> Result<FormResponse, Error> {
        self.accept(|host| {
            host.files.request()?;
            if host.request != Request::Run { return Err(Error::Unsupported("form submission")); }
            let path = resources::resolve(base, action)?;
            if path != form::PATH { return Err(Error::Unavailable(path)); }
            let text = form::echo(&mut host.files, body)?;
            Ok(FormResponse { path, text })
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
    if shell_interrupt::interrupted() { return 1; }
    let result = match cli::parse(args) {
        Ok(Action::Page(options)) => Shell::evaluate(options, run),
        Ok(Action::Help) => Ok(cli::help().into_bytes()),
        Ok(Action::Version) => Ok(cli::version().into_bytes()),
        Err(message) => {
            if shell_interrupt::interrupted() { return 1; }
            let _ = writeln!(stderr, "wsh: {message}. Try wsh -h");
            return 2;
        }
    };
    if shell_interrupt::interrupted() { return 1; }
    match result {
        Ok(output) => {
            let write = output.chunks(4096).try_for_each(|chunk| {
                if shell_interrupt::interrupted() { return Err(io::ErrorKind::Interrupted.into()); }
                stdout.write_all(chunk)
            });
            if let Err(error) = write.and_then(|()| stdout.flush()) {
                if shell_interrupt::interrupted() { return 1; }
                let _ = writeln!(stderr, "wsh: output failed: {error}");
                return 1;
            }
            0
        }
        Err(error) => {
            let _ = writeln!(stderr, "wsh: {error}");
            match error {
                Error::Unsupported(_) => 3,
                Error::Interrupted => 130,
                _ => 1,
            }
        }
    }
}

fn one_shot(args: impl IntoIterator<Item = OsString>, run: impl FnOnce(Document<'_>, &mut Shell) -> Result<(), Error>,
            stdout: impl Write, stderr: impl Write) -> ExitCode {
    shell_interrupt::run(|| ExitCode::from(command(args, run, stdout, stderr)))
}

fn run_document(cx: &js_engine::Context, document: Document<'_>, host: &mut Shell) -> Result<(), Error> {
    shell_interrupt::forward(cx.termination_flag().into_atomic())
        .map_err(|_| Error::Failed("cannot forward signals to the engine"))?;
    checkpoint()?;
    if matches!(document.request, Request::Layout | Request::Pixels)
        && let Some(path) = &host.font {
        let bytes = resources::read_font(path)?;
        checkpoint()?;
        let fonts = web_font::Fonts::new(&bytes, 0)
            .map_err(|_| Error::Unsupported("invalid default font"))?;
        let mut frame = fonts.frame()?;
        checkpoint()?;
        return web_page::run_in_with_text(cx, document, host, &mut frame);
    }
    web_page::run_in(cx, document, host)
}

fn evaluate_page(document: Document<'_>, host: &mut Shell) -> Result<(), Error> {
    // The engine's call guard needs known stack bounds. Give it the same
    // stack as vsh and keep the context on that thread through destruction.
    std::thread::scope(|scope| {
        let agent = std::thread::Builder::new().stack_size(32 << 20)
            .spawn_scoped(scope, move || {
                checkpoint()?;
                let cx = js_engine::Context::new(web_page::DEFAULT_HEAP_BYTES, false)
                    .map_err(|_| Error::Limit)?;
                run_document(&cx, document, host)
            })
            .map_err(|_| Error::Failed("cannot start the engine thread"))?;
        agent.join().map_err(|_| Error::Failed("engine thread panicked"))?
    })
}

fn main() -> ExitCode {
    one_shot(std::env::args_os().skip(1), evaluate_page, io::stdout(), io::stderr())
}

#[cfg(test)]
mod tests;
