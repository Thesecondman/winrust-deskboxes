use crate::*;
use std::{process::Command, thread, time::Duration};
const COMMANDS: &[u8] = include_bytes!("../mods/deskboxes.txt");
const WIDGET: &[u8] = include_bytes!("../mods/deskboxes-bar.rhai");

fn cli_log_path() -> PathBuf {
    env::var_os("TEMP")
        .or_else(|| env::var_os("TMP"))
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("DeskBoxes-cli.log")
}
pub fn begin_cli_log(label: &str) {
    let path = cli_log_path();
    let _ = fs::write(&path, format!("[{label}] started\n"));
}
pub fn log_cli(message: &str) {
    use std::io::Write;
    let path = cli_log_path();
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}
fn context(step: &str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{step}: {error}"))
}

fn stop() -> io::Result<bool> {
    unsafe {
        let old = host();
        if old.is_null() {
            log_cli("stop: no running host window");
            return Ok(false);
        }
        let id = desktops::pid(old);
        let name = desktops::exe_name(id);
        if !name.eq_ignore_ascii_case("deskboxes.exe") {
            let err = io::Error::other(format!(
                "另一个进程占用了 DeskBoxes 窗口名（PID {id}，映像 {name:?}）。"
            ));
            log_cli(&format!("stop failed: {err}"));
            return Err(err);
        }
        log_cli(&format!("stop: asking legacy host PID {id} to exit"));
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        if process.is_null() {
            let error = io::Error::last_os_error();
            if host().is_null() {
                log_cli("stop: host exited before OpenProcess");
                return Ok(true);
            }
            let err = context(&format!("打开旧版 DeskBoxes 进程 PID {id}"), error);
            log_cli(&format!("stop failed: {err}"));
            return Err(err);
        }
        let message = ipc();
        let posted = if message == 0 {
            0
        } else {
            PostMessageW(old, message, 11, 0)
        };
        let post_error = if posted == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        log_cli(&format!("stop: posted exit IPC={posted}"));
        let wait = WaitForSingleObject(process, 20000);
        CloseHandle(process);
        if wait == WAIT_OBJECT_0 {
            log_cli("stop: legacy host exited");
            return Ok(true);
        }
        let err = if let Some(error) = post_error {
            io::Error::new(
                error.kind(),
                format!("向旧版 DeskBoxes 发送退出命令失败（{error}）；请先从托盘退出旧版。"),
            )
        } else if wait == WAIT_TIMEOUT {
            io::Error::other("旧版 DeskBoxes 在 20 秒内未退出，请先从托盘退出旧版后重试。")
        } else {
            io::Error::last_os_error()
        };
        log_cli(&format!("stop failed: {err}"));
        Err(err)
    }
}

fn launch_and_wait(exe: &Path) -> io::Result<()> {
    log_cli("start: launching new host");
    let mut child = Command::new(exe)
        .spawn()
        .map_err(|error| context("启动新版 DeskBoxes", error))?;
    for _ in 0..120 {
        if let Some(status) = child.try_wait()? {
            let err = io::Error::other(format!("DeskBoxes 启动后提前退出（{status:?}）。"));
            log_cli(&format!("start failed: {err}"));
            return Err(err);
        }
        let h = host();
        if !h.is_null()
            && desktops::pid(h) == child.id()
            && !unsafe { GetPropW(h, READY) }.is_null()
        {
            log_cli(&format!("start: new host ready PID {}", child.id()));
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let err = io::Error::other("DeskBoxes 未能在 12 秒内就绪。");
    log_cli(&format!("start failed: {err}"));
    Err(err)
}

fn previous(p: &Path) -> PathBuf {
    p.with_file_name(format!(
        "{}.previous",
        p.file_name().unwrap().to_string_lossy()
    ))
}

fn replace(files: &[(&Path, &[u8])]) -> io::Result<()> {
    for (p, _) in files {
        if p.exists() {
            let backup = previous(p);
            log_cli(&format!("backup: {} -> {}", p.display(), backup.display()));
            fs::copy(p, &backup).map_err(|error| {
                context(
                    &format!("备份 {} 到 {}", p.display(), backup.display()),
                    error,
                )
            })?;
        }
    }
    for (p, bytes) in files {
        log_cli(&format!("write: {}", p.display()));
        model::write(p, bytes).map_err(|error| context(&format!("替换 {}", p.display()), error))?;
    }
    Ok(())
}

fn rollback(files: &[(&Path, &[u8])], existed: &[bool; 3]) -> io::Result<()> {
    let mut first_error = None;
    for (i, (p, bytes)) in files.iter().enumerate() {
        if fs::read(p).ok().as_deref() != Some(*bytes) {
            continue;
        }
        let restored = if existed[i] && previous(p).exists() {
            fs::copy(previous(p), p).map(|_| ())
        } else if !existed[i] {
            fs::remove_file(p)
        } else {
            Ok(())
        };
        match restored {
            Ok(()) => log_cli(&format!("rollback: restored {}", p.display())),
            Err(error) => {
                log_cli(&format!("rollback failed for {}: {error}", p.display()));
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

pub fn deploy(install: bool) -> io::Result<()> {
    begin_cli_log(if install { "install" } else { "uninstall" });
    let result = deploy_inner(install);
    match &result {
        Ok(()) => log_cli("result: ok"),
        Err(error) => log_cli(&format!("result: failed: {error}")),
    }
    result
}

fn deploy_inner(install: bool) -> io::Result<()> {
    let local = PathBuf::from(
        env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA required"))?,
    );
    let exe = local.join("WinRust/deskboxes/DeskBoxes.exe");
    let source = env::current_exe().map_err(|error| context("定位当前发布包", error))?;
    log_cli(&format!(
        "paths: source={} target={}",
        source.display(),
        exe.display()
    ));
    if exe.exists() && source.canonicalize()? == exe.canonicalize()? {
        return Err(io::Error::other("请从解压后的发布包运行安装或卸载命令。"));
    }
    let mods = roaming().join("WinRust/mods");
    let txt = mods.join("deskboxes.txt");
    let widget = mods.join("deskboxes-bar.rhai");
    let binary = fs::read(&source).map_err(|error| context("读取发布包", error))?;
    let files: [(&Path, &[u8]); 3] = [(&exe, &binary), (&txt, COMMANDS), (&widget, WIDGET)];
    if !install {
        if exe.exists()
            && fs::read(&exe).map_err(|error| context("读取已安装版本", error))? != binary
        {
            return Err(io::Error::other(
                "安装版本不同，请使用相同版本的发布包卸载。",
            ));
        }
        stop()?;
        for (p, bytes) in files {
            if p.exists()
                && fs::read(p).map_err(|error| context(&format!("读取 {}", p.display()), error))?
                    == bytes
            {
                log_cli(&format!("remove: {}", p.display()));
                fs::remove_file(p)
                    .map_err(|error| context(&format!("删除 {}", p.display()), error))?;
            }
        }
        let ini = mods.join("settings/deskboxes-bar.ini");
        if fs::read(&ini).ok().as_deref() == Some(b"pill = \n") {
            fs::remove_file(&ini).map_err(|error| context("清理顶栏设置", error))?;
        }
        return Ok(());
    }
    let cfg = roaming().join("DeskBoxes/config.json");
    if cfg.exists() {
        let parsed = Config::read(&cfg).map_err(|error| context("解析旧版配置", error))?;
        log_cli(&format!(
            "config: parsed boxes={} desktops={}",
            parsed.boxes.len(),
            parsed.virtual_desktops.len()
        ));
    }
    let existed = files.map(|(p, _)| p.exists());
    if cfg.exists() {
        let backup = previous(&cfg);
        log_cli(&format!(
            "config: backup {} -> {}",
            cfg.display(),
            backup.display()
        ));
        fs::copy(&cfg, &backup).map_err(|error| context("备份旧版配置", error))?;
    }
    let running = stop()?;
    let outcome = replace(&files).and_then(|_| launch_and_wait(&exe));
    if let Err(err) = outcome {
        log_cli(&format!("install failed: {err}"));
        let rollback_error = rollback(&files, &existed).err();
        let mut restart_error = None;
        if running && exe.exists() {
            log_cli("rollback: restarting previous host");
            if let Err(error) = Command::new(&exe).spawn() {
                log_cli(&format!("rollback restart failed: {error}"));
                restart_error = Some(error);
            }
        }
        let mut detail = err.to_string();
        if let Some(error) = rollback_error {
            detail.push_str(&format!("；回滚失败: {error}"));
        }
        if let Some(error) = restart_error {
            detail.push_str(&format!("；旧版未能重新启动: {error}"));
        }
        return Err(io::Error::new(err.kind(), detail));
    }
    Ok(())
}
