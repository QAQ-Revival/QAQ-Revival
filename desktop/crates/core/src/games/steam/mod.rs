//! Playing the official clients through Steam, with the Steam bridge program.

pub mod bridge;

pub use bridge::{
    ChannelId, LaunchMethod, SteamAutomation, SteamBridgeChange, SteamBridgeOptions, SteamBridgeStatus, SteamGameStatus,
};
