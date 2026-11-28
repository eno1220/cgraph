use anyhow::Result;
use cgraph::{
    cli::{Cli, Command},
    config::Config,
    model::SubgraphQuery,
    output::{agent_guide, skeleton, subgraph},
    parser, resolver, server,
};
use clap::Parser;

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Serve {
            path,
            host,
            port,
            open,
            view,
            resolution,
        } => {
            server::serve(&path, &host, port, open, &resolution, &view).await?;
        }
        Command::Skeleton {
            path,
            target,
            lang,
            format,
            no_comments,
        } => {
            let (_, files) = parser::scan(&path, target.as_deref(), lang)?;
            skeleton::write(std::io::stdout().lock(), files, format, no_comments)?;
        }
        Command::Subgraph {
            symbol,
            path,
            depth,
            direction,
            format,
            resolution,
        } => {
            let (root, files) = parser::scan(&path, None, None)?;
            let mut config = Config::load(&root)?;
            resolution.apply(&mut config);
            let graph = resolver::resolve(&root, &files, config.resolver.default, &config)?;
            let graph = subgraph::extract(
                graph,
                &SubgraphQuery {
                    symbol,
                    depth,
                    direction,
                },
            )?;
            subgraph::write(std::io::stdout().lock(), &graph, format)?;
        }
        Command::AgentGuide => {
            use std::io::Write;
            std::io::stdout()
                .lock()
                .write_all(agent_guide::GUIDE.as_bytes())?;
        }
    }
    Ok(())
}
