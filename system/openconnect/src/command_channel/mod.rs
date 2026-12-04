#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// What a session asks of the OS to send openconnect its commands from other threads.
pub trait CommandChannel {
    /// The channel openconnect takes a session's commands through.
    type Channel;
    /// What openconnect gives in place of a channel it could not make.
    const CHANNEL_ERROR: Self::Channel;

    /// Sends `command` through `channel`, the channel of a live session.
    fn send_command(channel: Self::Channel, command: u8);
}
