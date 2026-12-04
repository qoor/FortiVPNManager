mod command;

use std::ffi::c_int;

use super::CommandChannel;
use crate::Session;

impl CommandChannel for Session<'_> {
    type Channel = c_int;
    const CHANNEL_ERROR: c_int = -1;

    fn send_command(channel: c_int, command: u8) {
        command::send_command(channel, command);
    }
}
