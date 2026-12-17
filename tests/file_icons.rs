use ai_terminal::file_icons;

#[test]
fn common_languages_use_qoders_seti_definitions_and_colors() {
    let theme: serde_json::Value = serde_json::from_str(include_str!(
        "../assets/file-icons/aicoding-seti-icon-theme.json"
    ))
    .unwrap();
    for (path, language) in [
        ("tool.py", "python"),
        ("index.html", "html"),
        ("style.css", "css"),
        ("app.js", "javascript"),
        ("app.ts", "typescript"),
        ("app.rs", "rust"),
        ("app.go", "go"),
        ("main.c", "c"),
        ("main.cpp", "cpp"),
        ("Main.cs", "csharp"),
        ("build.ps1", "powershell"),
        ("build.sh", "shellscript"),
        ("query.sql", "sql"),
        ("component.jsx", "javascriptreact"),
        ("component.tsx", "typescriptreact"),
    ] {
        let name = theme["languageIds"][language].as_str().unwrap();
        let color = theme["iconDefinitions"][name]["fontColor"]
            .as_str()
            .map_or(ai_terminal::chrome::TEXT, |color| {
                egui::Color32::from_hex(color).unwrap()
            });
        let icon = file_icons::icon(path, false);
        assert_eq!(icon.name, name, "{path}");
        assert_eq!(icon.color, color, "{path}");
    }
}

#[test]
fn official_filename_and_language_associations_take_precedence() {
    for (path, name) in [
        (r"C:\项目\INDEX.HTML", "_html_3"),
        (r"C:\项目\README.MD", "_info"),
        (r"C:\项目\Compose.Local.YML", "_docker_3"),
        (".gitignore", "_git"),
        (".gitattributes", "_git"),
        ("compose.yaml", "_docker_3"),
        ("docker-compose.ops.yml", "_docker_3"),
        ("config.yaml", "_yml"),
        ("CHANGELOG.md", "_clock"),
        ("验收指南.md", "_markdown"),
        ("tsconfig.json", "_tsconfig"),
        ("tsconfig.node.json", "_json"),
        ("vite.config.ts", "_vite"),
        (".env.example", "_config"),
        (".env.production.local", "_config"),
        ("package.json", "_json"),
        (".node-version", "_default"),
    ] {
        assert_eq!(file_icons::icon(path, false).name, name, "{path}");
    }
    for (path, color) in [
        (".gitignore", "#757575"),
        ("compose.local.yml", "#89B4FF"),
        ("README.md", "#89B4FF"),
        ("tsconfig.json", "#94E98F"),
        ("验收指南.md", "#89B4FF"),
    ] {
        assert_eq!(
            file_icons::icon(path, false).color,
            egui::Color32::from_hex(color).unwrap()
        );
    }
}

#[test]
fn document_media_and_unknown_types_use_native_fallbacks() {
    for (path, name) in [
        ("photo.png", "_image"),
        ("vector.svg", "_svg"),
        ("sound.mp3", "_audio"),
        ("clip.mp4", "_video"),
        ("manual.pdf", "_pdf"),
        ("archive.zip", "_zip_1"),
        ("table.csv", "_csv"),
        ("table.xlsx", "_xls"),
        ("document.docx", "_word"),
        ("font.ttf", "_font"),
        ("unknown.custom", "_default"),
        ("no_extension", "_default"),
    ] {
        assert_eq!(file_icons::icon(path, false).name, name, "{path}");
    }
    assert_eq!(file_icons::icon("unknown.custom", true).name, "file-binary");
    assert_eq!(file_icons::icon("photo.png", true).name, "_image");
}
