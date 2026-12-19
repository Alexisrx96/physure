use tiny_http::{Response, Server};
#[cfg(test)]
use physure_script::value::PhsValue;
use crate::step::ExecutionStep;
use crate::html::report_page;

/// Where the live paper is served.
const ADDRESS: &str = "127.0.0.1:3000";

pub fn start_web_server(title: &str, code: &str, steps: &[ExecutionStep], theme: &str) -> Result<(), Box<dyn std::error::Error>> {
    let page = report_page(title, code, steps, theme);

    let server = Server::http(ADDRESS).map_err(|e| format!("{}", e))?;
    println!("Physure  http://{ADDRESS}\nPress Ctrl+C to stop the server.");
    let _ = open::that("http://localhost:3000");

    serve_page(&server, &page);
    Ok(())
}

/// Answers every request with the page, for as long as the server lives.
fn serve_page(server: &Server, page: &str) {
    for request in server.incoming_requests() {
        let response = Response::from_string(page)
            .with_header(tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap());
        let _ = request.respond(response);
    }
}

#[cfg(test)]
mod tests;
