//! The DLSS 5 model from GitHub, on the user's request. NVIDIA has no public download of it: the release
//! is a third party's copy of NVIDIA's own signed file. Archive and library are pinned by hash, and the
//! library then passes the same NVIDIA signature check as a file the user picks.

pub const VERSION: &str = "310.9.16";
pub const PAGE: &str = "https://github.com/RankFTW/rhi-repo/releases/tag/dlssnr-310.9.16-nvidia";
