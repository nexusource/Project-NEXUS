// AnchorDrive - NEXUS Game Launcher
// Java で動くランチャー（source.jar）を起動するためだけの「点火装置」。更新・取得などの処理はすべて Java 側が持つ。
//
// 誤検知（SmartScreen・ウイルス対策）を避けるための決まり：
//   ・通信しない。ダウンロードは画面に URL を出すだけ（自動で取得・実行しない）
//   ・何も書き込まない（設定・レジストリ・一時ファイルも作らない）
//   ・起動する別のプロセスは「java -version」と本体の java だけ
//   ・exe を圧縮（UPX など）しない
// 機能を足すと exe が変わり、SmartScreen の評判がやり直しになる。足す物は Java 側へ置く。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use hmac::{Hmac, Mac};
use sha2::Sha256;

// 推奨の Java の版。これが無い時は、動く最低の版（本体は Java 21 向けに作ってある）以上を使い、案内を出す（NeoErrorCode:105）
const RECOMMENDED_JAVA_MAJOR_VERSION: u32 = 25;
const MIN_JAVA_MAJOR_VERSION: u32 = 21;

// 起動に失敗した時に見せる配布ページ。画面に出すだけで、ここへアクセスはしない
const LATEST_RELEASE_URL: &str = "https://github.com/nexusource/Project-NEXUS";

// ランチャー（admin/NeoEngine/NeoEngine.java の LaunchTokenVerifier）と同じ値。守りの壁ではなく、
// jar を直接ダブルクリックされた時と見分けるための軽い印
const LAUNCH_SECRET: &str = "CHANGE_ME_TO_A_RANDOM_SHARED_SECRET_AND_KEEP_IN_SYNC_WITH_JAR";

const HEADER: &str = "# ⚓｜𝐏𝐫𝐨𝐣𝐞𝐜𝐭-𝐍𝐄𝐗𝐔𝐒 - This program connects your world to another world, unlocking the path to beyond event-horizon.";

#[cfg(windows)]
const JAVA_EXE: &str = "java.exe";
#[cfg(not(windows))]
const JAVA_EXE: &str = "java";

fn main() {
    ui::init();
    ui::line(HEADER);

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    // パックの中の nexusource（同梱の JDK とコンソール用の README がある）。その親がパックのフォルダ
    let root = pack_root(&exe_dir);
    let pack_dir = root.parent().map(Path::to_path_buf).unwrap_or_else(|| exe_dir.clone());

    // Mac は、ダウンロードした .app を勝手に別の場所（読み取り専用）へ移して開くことがある（App Translocation）。
    // その時はパックの中身が見えないので、理由と直し方を伝える
    if cfg!(target_os = "macos") && !root.is_dir() && exe_dir.to_string_lossy().contains("/AppTranslocation/") {
        fail("NeoErrorCode:106 | Translocated - Mac が安全のためアプリを別の場所で開いたので、パックの中身が見えません。\n\
              ターミナルで「xattr -dr com.apple.quarantine 」に続けて、展開したフォルダをドラッグして Enter を押し、開き直してください");
        return;
    }

    // 1. コンソール用の README を出す（無くても止めない）
    match std::fs::read_to_string(root.join("README.md")) {
        Ok(text) => {
            ui::line(&text);
            std::thread::sleep(std::time::Duration::from_secs(3));
            ui::clear();
        }
        Err(_) => ui::line("NeoErrorCode:103 | EchoVoid - READMEの表示に失敗"),
    }

    // 2. Java を探す。推奨の版が無ければ、版を問わずもう一度探して案内だけ出す
    let mut java = find_java(&root, RECOMMENDED_JAVA_MAJOR_VERSION);
    let mut below_recommended = false;
    if java.is_none() {
        java = find_java(&root, MIN_JAVA_MAJOR_VERSION);
        below_recommended = java.is_some();
    }
    let Some(java) = java else {
        fail("NeoErrorCode:101 | JavaNotFound - Java 21 以降（推奨 25）が見つかりません（https://adoptium.net/temurin/releases/?version=25）");
        return;
    };
    if below_recommended {
        ui::line(&format!(
            "NeoErrorCode:105 | VersionAdvisory - JAVA{RECOMMENDED_JAVA_MAJOR_VERSION}以上が推奨です。他では正常に動作しないことがあります"
        ));
        ui::line("");
    }

    // 3. 起動する jar：アプリデータの source.jar（ゲームが最新に保つ）、無ければパックの AltAnchor.jar
    let app_data_jar = app_data_dir().map(|d| d.join("source.jar"));
    let jar = match app_data_jar {
        Some(p) if p.is_file() => p,
        _ => pack_dir.join("AltAnchor.jar"),
    };
    if !jar.is_file() {
        fail("NeoErrorCode:102 | SourceNotFound - ソースファイル群の不足（繰り返すようなら再ダウンロード推奨）");
        return;
    }

    // 4. 起動して、終わるまで待つ。引数は「jar・パックの nexusource・時刻・印」
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let status = Command::new(&java)
        .arg("-jar")
        .arg(&jar)
        .arg(&root)
        .arg(timestamp.to_string())
        .arg(launch_token(timestamp))
        .status();
    match status {
        Ok(s) if s.success() => {}
        _ => fail("NeoErrorCode:104 | IgnitionFail - ゲームの起動に失敗（繰り返すようなら再ダウンロード推奨）"),
    }
}

/// パックの nexusource。Mac の .app の中から動く時は、.app の外（パックのフォルダ）を見る。
fn pack_root(exe_dir: &Path) -> PathBuf {
    let direct = exe_dir.join("nexusource");
    if direct.is_dir() {
        return direct;
    }
    // AnchorDrive.app/Contents/MacOS/AnchorDrive → .app の隣
    if let Some(outside) = exe_dir.ancestors().nth(3) {
        let candidate = outside.join("nexusource");
        if candidate.is_dir() {
            return candidate;
        }
    }
    direct
}

/// ランチャーが本体を置くアプリデータ（ランチャーの appDataRoot と同じ場所）。
fn app_data_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    if cfg!(windows) {
        let base = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join("AppData").join("Roaming")))?;
        Some(base.join("nexusource"))
    } else if cfg!(target_os = "macos") {
        Some(home?.join("Library").join("Application Support").join("nexusource"))
    } else {
        Some(home?.join(".config").join("nexusource"))
    }
}

fn launch_token(timestamp: u64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(LAUNCH_SECRET.as_bytes()).expect("HMAC は任意の長さの鍵を受け付ける");
    mac.update(timestamp.to_string().as_bytes());
    base64(&mac.finalize().into_bytes())
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// --- Java を探す：同梱 → JAVA_HOME → PATH → マイクラの Java → よくあるインストール先 ---

fn find_java(root: &Path, min_major: u32) -> Option<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    bundled_candidates(root)
        .into_iter()
        .chain(std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join("bin").join(JAVA_EXE)))
        .chain(path_candidates())
        .chain(minecraft_candidates())
        .chain(common_install_candidates())
        .filter(|p| p.is_file() && !is_macos_java_stub(p) && seen.insert(p.clone()))
        .find(|p| java_major_version(p).is_some_and(|v| v >= min_major))
}

/// Mac の /usr/bin/java は本物の Java ではなく、Java が無いと「入れますか」の画面を出す見本。
/// 入っている Java は /Library/Java/JavaVirtualMachines などから直接見つけるので、これは呼ばない。
fn is_macos_java_stub(p: &Path) -> bool {
    cfg!(target_os = "macos") && p == Path::new("/usr/bin/java")
}

/// パックの nexusource/jdk*/（Mac の JDK は jdk*/Contents/Home/）の java。
fn bundled_candidates(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in sorted_subdirs(root) {
        let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name.starts_with("jdk") {
            out.push(dir.join("bin").join(JAVA_EXE));
            out.push(dir.join("Contents").join("Home").join("bin").join(JAVA_EXE));
        }
    }
    out
}

/// PATH の各フォルダの java（別のプロセスを起動せずに調べる）。
fn path_candidates() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).map(|d| d.join(JAVA_EXE)).collect())
        .unwrap_or_default()
}

/// マイクラの公式ランチャーが入れた Java（runtime/java-runtime-*/<OS>/java-runtime-*/）。
/// 26.x は Java 25。名前を決め打ちにせず全部を見て、版の確かめは find_java に任せる。
fn minecraft_candidates() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        if let Some(local) = env("LOCALAPPDATA") {
            // Microsoft Store 版のランチャー
            roots.push(local.join("Packages").join("Microsoft.4297127D64EC6_8wekyb3d8bbwe").join("LocalCache").join("Local").join("runtime"));
        }
        for pf in [env("ProgramFiles(x86)"), env("ProgramFiles")].into_iter().flatten() {
            roots.push(pf.join("Minecraft Launcher").join("runtime"));
        }
        if let Some(roaming) = env("APPDATA") {
            roots.push(roaming.join(".minecraft").join("runtime"));
        }
    } else if let Some(home) = env("HOME") {
        roots.push(home.join("Library/Application Support/minecraft/runtime"));
        roots.push(home.join(".minecraft/runtime"));
        // Linux の Flatpak 版のランチャー
        roots.push(home.join(".var/app/com.mojang.Minecraft/.minecraft/runtime"));
    }
    let mut out = Vec::new();
    for root in roots {
        for runtime in sorted_subdirs(&root) {
            for platform in sorted_subdirs(&runtime) {
                for home in sorted_subdirs(&platform) {
                    push_java_homes(&mut out, &home);
                    out.push(home.join("jre.bundle").join("Contents").join("Home").join("bin").join(JAVA_EXE));
                }
            }
        }
    }
    // Prism Launcher（MultiMC の後継）が入れた Java
    for dir in prism_java_dirs() {
        for home in sorted_subdirs(&dir) {
            push_java_homes(&mut out, &home);
        }
    }
    out
}

fn prism_java_dirs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        env("APPDATA").map(|a| vec![a.join("PrismLauncher").join("java")]).unwrap_or_default()
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| vec![h.join("Library/Application Support/PrismLauncher/java")]).unwrap_or_default()
    } else {
        let data = env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share")));
        let mut v: Vec<PathBuf> = data.map(|d| vec![d.join("PrismLauncher/java")]).unwrap_or_default();
        if let Some(h) = env("HOME") {
            v.push(h.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher/java"));
        }
        v
    }
}

/// JDK のフォルダの java（ふつうの形と、Mac の Contents/Home の形）。
fn push_java_homes(out: &mut Vec<PathBuf>, home: &Path) {
    out.push(home.join("bin").join(JAVA_EXE));
    out.push(home.join("Contents").join("Home").join("bin").join(JAVA_EXE));
}

/// よくあるインストール先。各フォルダの下の JDK をすべて候補にする（版の確かめは find_java）。
fn common_install_candidates() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = env(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let mut bases: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for pf in [env("ProgramFiles"), env("ProgramW6432")].into_iter().flatten() {
            for vendor in ["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "Amazon Corretto", "BellSoft", "Semeru"] {
                bases.push(pf.join(vendor));
            }
        }
    } else if cfg!(target_os = "macos") {
        bases.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));
        if let Some(h) = &home {
            bases.push(h.join("Library/Java/JavaVirtualMachines"));
        }
        // Homebrew（Apple シリコンと Intel）
        for prefix in ["/opt/homebrew/opt", "/usr/local/opt"] {
            for dir in sorted_subdirs(Path::new(prefix)) {
                if dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with("openjdk")) {
                    bases.push(dir.join("libexec"));
                }
            }
        }
    } else {
        bases.push(PathBuf::from("/usr/lib/jvm"));
        bases.push(PathBuf::from("/usr/java"));
        bases.push(PathBuf::from("/opt/java"));
    }
    if let Some(h) = &home {
        bases.push(h.join(".jdks")); // IntelliJ IDEA が入れた JDK
        bases.push(h.join(".sdkman").join("candidates").join("java"));
    }
    let mut out = Vec::new();
    for base in bases {
        for dir in sorted_subdirs(&base) {
            push_java_homes(&mut out, &dir);
        }
    }
    out
}

fn sorted_subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|it| it.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs
}

/// 「java -version」の出力の version "…" から主の版を読む（"1.8.0" は 8、"25.0.4" は 25）。
fn java_major_version(java: &Path) -> Option<u32> {
    let mut cmd = Command::new(java);
    cmd.arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let rest = &text[text.find("version \"")? + 9..];
    let rest = rest.strip_prefix("1.").unwrap_or(rest);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// 失敗を伝えて、読めるまで待ってから終わる。
fn fail(message: &str) {
    ui::line(message);
    ui::line("");
    ui::line("最新版:");
    ui::line(LATEST_RELEASE_URL);
    ui::wait_for_key();
    ui::dialog(&format!("{message}\n\n最新版: {LATEST_RELEASE_URL}"));
}

// --- 画面への出し方（OS ごと） ---

mod ui {
    use std::io::{IsTerminal, Write};

    pub fn line(text: &str) {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    }

    /// 端末（コンソール）から人が見ているか。
    fn interactive() -> bool {
        std::io::stdout().is_terminal() && std::io::stdin().is_terminal()
    }

    pub fn wait_for_key() {
        if !interactive() {
            return;
        }
        line("");
        line("何かキーを押すと終了します...");
        read_key();
    }

    /// 端末が無い時（Mac の .app・Linux のファイル管理から起動した時）だけ、ダイアログで伝える。
    pub fn dialog(message: &str) {
        if interactive() || cfg!(windows) {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
            let _ = std::process::Command::new("osascript")
                .arg("-e")
                .arg(format!("display dialog \"{escaped}\" with title \"AnchorDrive\" buttons {{\"OK\"}} with icon stop"))
                .status();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            for (cmd, args) in [("zenity", vec!["--error", "--title=AnchorDrive", "--text"]), ("kdialog", vec!["--title", "AnchorDrive", "--error"])] {
                let mut c = std::process::Command::new(cmd);
                c.args(&args).arg(message);
                if c.status().is_ok() {
                    break;
                }
            }
        }
        let _ = message;
    }

    #[cfg(windows)]
    pub fn init() {
        use windows_sys::Win32::System::Console::*;
        unsafe {
            SetConsoleOutputCP(65001);
            // 黒い背景に明るい緑（前の版の color 0A と同じ）
            SetConsoleTextAttribute(GetStdHandle(STD_OUTPUT_HANDLE), FOREGROUND_GREEN | FOREGROUND_INTENSITY);
        }
    }

    #[cfg(not(windows))]
    pub fn init() {
        if std::io::stdout().is_terminal() {
            print!("\x1b[92m");
        }
    }

    #[cfg(windows)]
    pub fn clear() {
        use windows_sys::Win32::System::Console::*;
        if !std::io::stdout().is_terminal() {
            return;
        }
        unsafe {
            let h = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
            if GetConsoleScreenBufferInfo(h, &mut info) == 0 {
                return;
            }
            let cells = (info.dwSize.X as u32) * (info.dwSize.Y as u32);
            let origin = COORD { X: 0, Y: 0 };
            let mut written = 0u32;
            FillConsoleOutputCharacterW(h, b' ' as u16, cells, origin, &mut written);
            FillConsoleOutputAttribute(h, info.wAttributes, cells, origin, &mut written);
            SetConsoleCursorPosition(h, origin);
        }
    }

    #[cfg(not(windows))]
    pub fn clear() {
        if std::io::stdout().is_terminal() {
            print!("\x1b[2J\x1b[H");
            let _ = std::io::stdout().flush();
        }
    }

    #[cfg(windows)]
    fn read_key() {
        extern "C" {
            fn _getch() -> i32;
        }
        unsafe {
            _getch();
        }
    }

    #[cfg(not(windows))]
    fn read_key() {
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
