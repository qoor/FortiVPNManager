mod command;

use super::CommandChannel;
use crate::Session;

impl CommandChannel for Session<'_> {
    type Channel = usize;
    const CHANNEL_ERROR: usize = usize::MAX;

    fn send_command(channel: usize, command: u8) {
        command::send_command(channel, command);
    }
}
