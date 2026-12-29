//! 给 exe 加图标（`make_icon.py` 做的）、名字和清单（管理员权限、新样式按钮、按显示器真实像素画）。

const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls"
 version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
</windowsSettings></application></assembly>"#;

fn main() {
    const ICON: &str = "icon.ico";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    // 清单只给正式的 exe：测试程序带上它就要管理员权限，跑不起来
    let file = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.manifest");
    std::fs::write(&file, MANIFEST).expect("清单写不了");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO"); // 权限写在清单里，不用它自带的
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        file.display()
    );
    winresource::WindowsResource::new()
        .set_icon_with_id(ICON, "1")
        .set("ProductName", "WWR显血工具")
        .set("FileDescription", "WWR显血工具")
        .compile()
        .expect("给 exe 加图标失败");
}
