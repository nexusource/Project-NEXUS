// Windows の exe に、アイコンと版の情報（プロパティの「詳細」）を入れる。中身は anchordrive.rc。
fn main() {
    // build.rs は作る側の PC で動くので、cfg(windows) ではなく作る先の OS で分ける
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=anchordrive.rc");
        println!("cargo:rerun-if-changed=neo.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_resource_file("anchordrive.rc");
        res.compile().expect("リソースの作成に失敗");
    }
}
