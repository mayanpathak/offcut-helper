//! The engine of `--fake` (contract §11): the fake YouTube on a loopback
//! port and the fake yt-dlp inside the helper. No network, no installed
//! tools. Also what the server's tests run against.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fake_ytdlp::youtube::FakeYouTube;
use helper_core::Activity;
use helper_core::engine::{Engine, Timing};
use helper_core::hello;
use helper_core::join::Joiner;
use helper_core::net::{Client, Mode};
use helper_core::tools::Tools;
use helper_core::ytdlp::Source;

/// An engine on a newly started fake YouTube, with its own folder.
pub fn engine(
    data_dir: PathBuf,
    activity: Arc<Activity>,
) -> std::io::Result<(Engine, FakeYouTube)> {
    let youtube = FakeYouTube::start()?;
    let yt = youtube.clone();
    let source = Source::in_process(Box::new(move |id, first| {
        fake_ytdlp::details_for(id, &yt.base(), yt.generation(), first)
    }));
    let mut engine = Engine::new(
        source,
        Client::new(Mode::Loopback),
        Tools::default(),
        data_dir,
        activity,
    );
    engine.timing = Timing {
        retry_pause: Duration::from_millis(200),
        resume_pause: Duration::from_millis(200),
        index_pause: Duration::from_millis(20),
        ..Timing::default()
    };
    engine.joiner = Joiner::StandIn(fake_ytdlp::media::joined_stand_in);
    engine.set_versions(hello::Tools {
        ytdlp: Some(fake_ytdlp::VERSION.to_string()),
        deno: None,
        ffmpeg: None,
    });
    Ok((engine, youtube))
}

/// A fresh folder for a fake helper's files, under the system's temp folder.
pub fn temp_data_dir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("offcut-helper-{tag}-{}", std::process::id()))
}
