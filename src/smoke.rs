use crate::*;
use desktops::Task;

#[test]
fn switch_recovery_and_pinning_use_only_our_test_windows() {
    unsafe {
        let create = || {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("DeskBoxes test"),
                WS_POPUP,
                -30000,
                -30000,
                20,
                20,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        let h = create();
        let pin = create();
        assert!(!h.is_null() && !pin.is_null());
        ShowWindow(h, SW_SHOWNA);
        ShowWindow(pin, SW_SHOWNA);
        let mut d = Desktops::default();
        d.ledger = env::temp_dir().join(format!("deskboxes-test-{}.json", std::process::id()));
        for id in [h, pin] {
            d.tasks.push(Task {
                h: id,
                pid: std::process::id(),
                desk: 0,
                title: String::new(),
                exe: String::new(),
                pinned: id == pin,
            });
        }
        d.switch(1).unwrap();
        assert_eq!(IsWindowVisible(h), 0);
        assert_ne!(IsWindowVisible(pin), 0);
        d.switch(0).unwrap();
        assert_ne!(IsWindowVisible(h), 0);
        assert!(!d.ledger.exists());
        d.switch(1).unwrap();
        let mut restarted = Desktops::default();
        restarted.ledger = d.ledger.clone();
        restarted.recover().unwrap();
        assert_ne!(IsWindowVisible(h), 0);
        assert!(!d.ledger.exists());
        DestroyWindow(pin);
        DestroyWindow(h);
    }
}
#[test]
fn refuses_to_overwrite_broken_config() {
    let p = env::temp_dir().join(format!("deskboxes-invalid-{}.json", std::process::id()));
    fs::write(&p, b"{").unwrap();
    assert!(Config::load(&p, [0, 0, 1200, 800]).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"{");
    fs::remove_file(p).unwrap();
}
