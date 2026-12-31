mod input;
mod render;
mod resources;
use std::{
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    time::Instant,
};
use tiny_http::{Header, Method, Request, Response, Server};
const LIMIT: usize = 8 * 1024 * 1024;

fn handle(mut req: Request, engine: &mut render::Engine, parallel: bool) -> std::io::Result<bool> {
    let error = |status, msg: String| Response::from_string(msg).with_status_code(status);
    match (req.method(), req.url()) {
        (&Method::Get, "/health") => req.respond(Response::from_string("ok"))?,
        (&Method::Post, "/render") => {
            if !req.headers().iter().any(|h| {
                h.field.equiv("Content-Type")
                    && h.value
                        .as_str()
                        .split(';')
                        .next()
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
            }) {
                req.respond(error(415, "expected application/json".into()))?;
                return Ok(false);
            }
            let start = Instant::now();
            let mut body = Vec::new();
            if req.body_length().is_some_and(|n| n > LIMIT)
                || req
                    .as_reader()
                    .take(LIMIT as u64 + 1)
                    .read_to_end(&mut body)?
                    > LIMIT
            {
                req.respond(error(413, "book too large".into()))?;
                return Ok(false);
            }
            let result = catch_unwind(AssertUnwindSafe(|| {
                let (rows, edition) = input::request(&body)?;
                drop(body);
                engine.render(rows, parallel, edition)
            }));
            match result {
                Ok(Ok(bytes)) => {
                    let ms = start.elapsed().as_secs_f64() * 1000.;
                    req.respond(
                        Response::from_data(bytes)
                            .with_header(
                                Header::from_bytes("Cache-Control", "private, no-store").unwrap(),
                            )
                            .with_header(
                                Header::from_bytes("Content-Type", "application/pdf").unwrap(),
                            )
                            .with_header(
                                Header::from_bytes("Server-Timing", format!("render;dur={ms:.2}"))
                                    .unwrap(),
                            ),
                    )?;
                }
                Ok(Err(e)) => req.respond(error(422, e))?,
                Err(_) => {
                    if req.respond(error(500, "render failed".into())).is_err() {
                        eprintln!("client disconnected")
                    }
                    return Ok(true);
                }
            }
        }
        _ => req.respond(error(404, "unknown route".into()))?,
    }
    Ok(false)
}
fn main() -> Result<(), String> {
    use krilla::PageCompression;
    let compression = match std::env::var("PAGEX_PAGE_COMPRESSION").as_deref() {
        Ok("1") => PageCompression::Fast,
        Ok("3") | Err(std::env::VarError::NotPresent) => PageCompression::Balanced,
        Ok("6") => PageCompression::Standard,
        _ => return Err("PAGEX_PAGE_COMPRESSION must be 1, 3 or 6".into()),
    };
    let subset_fonts = match std::env::var("PAGEX_PRERENDER_FONTS").as_deref() {
        Ok("shared") => false,
        Ok("subset") | Err(std::env::VarError::NotPresent) => true,
        _ => return Err("PAGEX_PRERENDER_FONTS must be shared or subset".into()),
    };
    let parallel = match std::env::var("PAGEX_WORKERS").as_deref() {
        Ok("1") => false,
        Ok("2") | Err(std::env::VarError::NotPresent) => true,
        _ => return Err("PAGEX_WORKERS must be 1 or 2".into()),
    };
    let requests = match std::env::var("PAGEX_REQUEST_WORKERS").as_deref() {
        Ok("1") | Err(std::env::VarError::NotPresent) => 1,
        Ok("2") => 2,
        _ => return Err("PAGEX_REQUEST_WORKERS must be 1 or 2".into()),
    };
    let port = std::env::var("PAGEX_PORT")
        .unwrap_or_else(|_| "8787".into())
        .parse::<u16>()
        .map_err(|_| "invalid port")?;
    let bind = std::env::var("PAGEX_BIND")
        .unwrap_or_else(|_| "127.0.0.1".into())
        .parse::<std::net::IpAddr>()
        .map_err(|_| "PAGEX_BIND must be an IP address")?;
    let root = std::env::var_os("PAGEX_RESOURCES")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ".".into());
    let data = resources::Resources::load(std::path::Path::new(&root))?;
    let mut engine = render::Engine::new(&data, compression)?;
    if let Some(path) = std::env::var_os("PAGEX_PRERENDER").filter(|p| !p.is_empty()) {
        let start = Instant::now();
        let mut raw = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut raw))
            .map_err(|e| format!("cannot load PAGEX_PRERENDER: {e}"))?;
        if raw.len() > LIMIT {
            return Err("preload exceeds 8 MiB".into());
        }
        let count = engine.preload(input::parse(&raw)?, subset_fonts)?;
        eprintln!(
            "preloaded {count} forms in {} ms",
            start.elapsed().as_millis()
        );
    }
    let second = (requests == 2).then(|| engine.fork()).transpose()?;
    let server = Server::http((bind, port)).map_err(|e| e.to_string())?;
    eprintln!("listening on {}", server.server_addr());
    let serve = |mut worker: render::Engine<'_>| {
        // tiny_http distributes requests across concurrent receivers.
        for req in server.incoming_requests() {
            match handle(req, &mut worker, parallel) {
                Ok(true) => match worker.fork() {
                    Ok(clean) => worker = clean,
                    Err(e) => {
                        eprintln!("cannot rebuild render worker: {e}");
                        std::process::exit(1);
                    }
                },
                Ok(false) => (),
                Err(e) => eprintln!("request I/O: {e}"),
            }
        }
    };
    std::thread::scope(|scope| {
        if let Some(worker) = second {
            scope.spawn(|| serve(worker));
        }
        serve(engine);
    });
    Ok(())
}
