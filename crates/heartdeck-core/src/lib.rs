//! Everything in HeartDeck that does not need a window: decoding sensor packets,
//! the simulator, the current heart rate state, themes, recorded sessions and the settings file.

pub mod ble;
pub mod engine;
pub mod hrs;
pub mod logfile;
pub mod server;
pub mod session;
pub mod settings;
pub mod sim;
pub mod state;
pub mod themes;
pub mod zones;
