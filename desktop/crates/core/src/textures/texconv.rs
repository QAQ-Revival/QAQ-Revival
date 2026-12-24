//! Converts textures with Microsoft's texconv from DirectXTex, which is shipped with the manager.

use std::{
    fs,
    sync::{Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use super::{
    optimize::{ConvertJob, Converter, ConverterStatus},
    scan::Plan,
};
use crate::{
    prelude::*,
    support::hash::sha256_file,
    system::launch::{self, Program},
    task::CancelToken,
};

/// The release `texconv.exe` is from, `microsoft/DirectXTex` "dec2026" under the MIT licence.
/// Replacing the file means updating both values.
const VERSION: &str = "2026.12.15.2";
const SHA256: &str = "0b45ededa2cd2ef99e90bdbbc4c201ed96e1cf6497ce188c8a6aedca91f7fa3c";

const BASE_TIME: Duration = Duration::from_secs(120);
/// For the slowest case, BC7 on the processor.
const TIME_PER_MEGAPIXEL: Duration = Duration::from_secs(15);

pub struct Texconv {
    program: PathBuf,
    sha256: &'static str,
    /// The size and time of the file whose digest was compared last, and whether it was right.
    verified: Mutex<Option<(u64, SystemTime, bool)>>,
}

/// Format names carry sRGB: a source with it keeps it, so no gamma step is added or removed. The
/// output always has the DX10 header, so what is read back is the format asked for. Alpha is
/// filtered apart, because Mods keep masks and data in it.
fn arguments(job: &ConvertJob, folder: &Path, gpu: bool) -> Vec<std::ffi::OsString> {
    let Plan { format, width, height, mips } = job.plan;
    let mut arguments: Vec<std::ffi::OsString> = ["-nologo", "-y", "-dx10", "-sepalpha", "-f", format].map(Into::into).into();
    for (name, value) in [("-w", width), ("-h", height), ("-m", mips)] {
        arguments.extend([name.into(), value.to_string().into()]);
    }
    if !gpu {
        arguments.push("-nogpu".into());
    }
    arguments.extend(["-o".into(), folder.into(), "--".into(), job.input.into()]);
    arguments
}

impl Texconv {
    pub fn bundled() -> Self {
        Self::new(paths::resources_dir().join("texconv.exe"), SHA256)
    }

    fn new(program: PathBuf, sha256: &'static str) -> Self {
        Self { program, sha256, verified: Mutex::default() }
    }

    fn run(&self, job: &ConvertJob, folder: &Path, gpu: bool, cancel: &CancelToken) -> Result<bool> {
        let megapixels = (u64::from(job.plan.width) * u64::from(job.plan.height)).div_ceil(1_000_000) as u32;
        let output = Program::new(&self.program)
            .args(arguments(job, folder, gpu))
            .timeout(BASE_TIME + TIME_PER_MEGAPIXEL * megapixels)
            .cancel(cancel)
            .run()
            .map_err(|error| if error_code(&error) == Some(launch::TIMED_OUT) { Error::msg(t!("settings.textures.errors.timeout")) } else { error })?;
        if output.is_success() {
            return Ok(true);
        }
        let said = format!("{}{}", output.text(), output.error_text());
        let lines: Vec<&str> = said.trim().lines().collect();
        let message = format!("texconv {}: {}", output.code, lines[lines.len().saturating_sub(3)..].join(" "));
        if gpu && (job.plan.format.starts_with("BC6H_") || job.plan.format.starts_with("BC7_")) {
            // Those two are compressed on the graphics card, which may refuse.
            warn!("{message}");
            return Ok(false);
        }
        bail!(message)
    }
}

impl Converter for Texconv {
    fn id(&self) -> &str {
        "texconv"
    }

    fn status(&self) -> ConverterStatus {
        let Ok((size, modified)) = fs::metadata(&self.program).and_then(|data| Ok((data.len(), data.modified()?))) else {
            return ConverterStatus::Missing;
        };
        let mut verified = self.verified.lock().unwrap_or_else(PoisonError::into_inner);
        let right = match *verified {
            Some((known_size, known_time, right)) if (known_size, known_time) == (size, modified) => right,
            _ => sha256_file(&self.program).is_ok_and(|digest| digest == self.sha256),
        };
        *verified = Some((size, modified, right));
        if right { ConverterStatus::Ready { label: format!("texconv {VERSION}") } } else { ConverterStatus::WrongChecksum }
    }

    /// texconv names its output after the input, so it writes into a folder of its own beside
    /// `output`.
    fn convert(&self, job: &ConvertJob, cancel: &CancelToken) -> Result<()> {
        self.status().require()?;
        let mut folder = job.output.as_os_str().to_owned();
        folder.push(".texconv");
        let folder = PathBuf::from(folder);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder)?;
        let result = (|| {
            if !self.run(job, &folder, true, cancel)? {
                self.run(job, &folder, false, cancel)?;
            }
            let produced = folder.join(job.input.file_stem().unwrap_or_default()).with_added_extension("dds");
            Ok(fs::rename(produced, job.output)?)
        })();
        let _ = fs::remove_dir_all(&folder);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::textures::formats::{DdsHeader, Header, read_header, tests::Dds};

    fn header(file: &Path) -> DdsHeader {
        match read_header(file, fs::metadata(file).unwrap().len()).unwrap().unwrap() {
            Header::Dds(header) => header,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_bundled_program_converts_to_exactly_what_is_asked() {
        let texconv = Texconv::bundled();
        assert!(matches!(texconv.status(), ConverterStatus::Ready { .. }));
        let folder = tempfile::tempdir().unwrap();
        let sources = folder.path().join("输入 目录");
        fs::create_dir(&sources).unwrap();
        for (index, (source, plan)) in [
            (Dds::new("R8G8B8A8_UNORM_SRGB", 256, 256, 1), ("BC7_UNORM_SRGB", 256, 256, 9)),
            (Dds::new("R8G8B8A8_UNORM", 512, 256, 1), ("BC7_UNORM", 256, 128, 9)),
            (Dds::new("R8G8_UNORM", 128, 128, 1), ("BC5_UNORM", 128, 128, 8)),
        ]
        .into_iter()
        .enumerate()
        {
            let input = sources.join(format!("源 {index}.x.dds"));
            fs::write(&input, source.file()).unwrap();
            let target = folder.path().join(format!("输出 {index}"));
            fs::create_dir(&target).unwrap();
            let output = target.join("out.dds");
            let plan = Plan { format: plan.0.into(), width: plan.1, height: plan.2, mips: plan.3 };
            texconv.convert(&ConvertJob { input: &input, output: &output, plan: &plan }, &CancelToken::new()).unwrap();
            let made = header(&output);
            assert_eq!((made.format.unwrap().name, made.width, made.height, made.mips), (plan.format.as_str(), plan.width, plan.height, plan.mips));
            assert!(!made.truncated);
            assert_eq!(fs::read(&input).unwrap(), source.file());
            assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        }
    }

    #[test]
    fn another_program_is_never_started_and_a_cancel_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(Texconv::new(folder.path().join("none.exe"), SHA256).status(), ConverterStatus::Missing);
        let input = folder.path().join("a.dds");
        fs::write(&input, Dds::new("R8G8B8A8_UNORM", 2048, 2048, 1).file()).unwrap();
        let output = folder.path().join("b.dds");
        let plan = Plan { format: "BC7_UNORM".into(), width: 2048, height: 2048, mips: 12 };
        let job = ConvertJob { input: &input, output: &output, plan: &plan };
        let wrong = Texconv::new(paths::resources_dir().join("texconv.exe"), "0");
        assert_eq!(wrong.status(), ConverterStatus::WrongChecksum);
        assert_eq!(wrong.convert(&job, &CancelToken::new()).unwrap_err().to_string(), t!("settings.textures.errors.checksum"));
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(is_canceled(&Texconv::bundled().convert(&job, &cancel).unwrap_err()));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
