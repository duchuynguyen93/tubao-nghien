//! `tubao-nghien-mcp`: what an MCP client runs. Passes lines between its stdio and the open app.

fn main() -> std::io::Result<()> {
    let (input, output) = (std::io::stdin().lock(), std::io::stdout().lock());
    match tubao_nghien_mcp::data_dir() {
        Ok(dir) => tubao_nghien_mcp::relay(input, output, &tubao_nghien_mcp::socket_path(&dir)),
        Err(why) => tubao_nghien_mcp::refuse(input, output, &why),
    }
}
