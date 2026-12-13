import hashlib
import msilib
import msilib.schema
import msilib.sequence
import os
import pathlib
import shutil
import sys
import tempfile

UPGRADE_CODE = "{C9B4408E-A3C3-4D21-AE04-1F457E64FB2D}"


def build_msi(version: str, root: pathlib.Path) -> pathlib.Path:
    dist_dir = root / "dist"
    dist_dir.mkdir(parents=True, exist_ok=True)
    msi_path = dist_dir / f"RustLive-{version}-windows-x64.msi"
    if msi_path.exists():
        msi_path.unlink()

    stage = pathlib.Path(tempfile.mkdtemp(prefix="rustlive-msi-"))
    try:
        shutil.copy2(root / "target" / "release" / "rustlive.exe", stage / "RustLive.exe")
        for doc in ("LICENSE", "NOTICE.md", "THIRD_PARTY_LICENSES.md"):
            shutil.copy2(root / doc, stage / doc)

        product_code = msilib.gen_uuid()
        db = msilib.init_database(
            str(msi_path),
            msilib.schema,
            "RustLive",
            product_code,
            version,
            "RonalSM",
        )
        msilib.add_tables(db, msilib.sequence)

        # x64 per-user MSI (2 = compressed, 8 = no elevated privileges required)
        summary = db.GetSummaryInformation(10)
        summary.SetProperty(msilib.PID_TEMPLATE, "x64;1033")
        summary.SetProperty(msilib.PID_WORDCOUNT, 2 | 8)
        summary.SetProperty(msilib.PID_COMMENTS, "RustLive - Native live streaming app for Windows")
        summary.Persist()
        del summary

        msilib.add_data(
            db,
            "Property",
            [
                ("UpgradeCode", UPGRADE_CODE),
                ("MSIINSTALLPERUSER", "1"),
                ("ARPPRODUCTICON", "AppIcon.ico"),
                ("ARPURLINFOABOUT", "https://github.com/RonalSM/RustLive"),
                ("ARPNOMODIFY", "1"),
            ],
        )

        msilib.add_data(
            db,
            "Icon",
            [("AppIcon.ico", msilib.Binary(str(root / "resources" / "windows" / "AppIcon.ico")))],
        )

        # Directory hierarchy: LocalAppDataFolder\Programs\RustLive & ProgramMenuFolder\RustLive
        cab = msilib.CAB("rustlive")
        feature = msilib.Feature(db, "MainFeature", "RustLive", "RustLive", 1, directory="INSTALLFOLDER")

        root_dir = msilib.Directory(db, cab, None, ".", "TARGETDIR", "SourceDir")
        local_appdata = msilib.Directory(db, cab, root_dir, ".", "LocalAppDataFolder", ".")
        programs = msilib.Directory(db, cab, local_appdata, "Programs", "LocalProgramsFolder", "Programs")
        install_dir = msilib.Directory(db, cab, programs, "RustLive", "INSTALLFOLDER", "RustLive")

        prog_menu = msilib.Directory(db, cab, root_dir, ".", "ProgramMenuFolder", ".")
        menu_dir = msilib.Directory(db, cab, prog_menu, "RustLive", "ApplicationProgramsFolder", "RustLive")

        # Main files component (HKCU keypath for per-user MSI)
        install_dir.start_component("MainExecutable", feature=feature, flags=256)
        msilib.add_data(
            db,
            "Registry",
            [("RustLiveInstalledKey", 1, r"Software\RonalSM\RustLive", "installed", "#1", "MainExecutable")],
        )
        for fname in ("RustLive.exe", "LICENSE", "NOTICE.md", "THIRD_PARTY_LICENSES.md"):
            install_dir.add_file(fname, src=str(stage / fname))

        # Start Menu shortcut component (HKCU keypath)
        menu_dir.start_component("ApplicationShortcut", feature=feature, flags=4)
        msilib.add_data(
            db,
            "Registry",
            [("RustLiveShortcutKey", 1, r"Software\RonalSM\RustLive", "shortcut", "#1", "ApplicationShortcut")],
        )
        msilib.add_data(
            db,
            "Shortcut",
            [
                (
                    "StartMenuShortcut",
                    "ApplicationProgramsFolder",
                    "RustLive",
                    "ApplicationShortcut",
                    "[INSTALLFOLDER]RustLive.exe",
                    None,
                    "RustLive - Native live streaming app for Windows",
                    None,
                    "AppIcon.ico",
                    0,
                    None,
                    "INSTALLFOLDER",
                )
            ],
        )
        msilib.add_data(db, "RemoveFile", [("CleanStartMenu", "ApplicationShortcut", None, "ApplicationProgramsFolder", 2)])

        # MajorUpgrade table so newer versions upgrade cleanly
        msilib.add_data(
            db,
            "Upgrade",
            [
                (UPGRADE_CODE, None, version, None, 1, None, "WIX_UPGRADE_DETECTED"),
                (UPGRADE_CODE, version, None, None, 2, None, "WIX_DOWNGRADE_DETECTED"),
            ],
        )

        # Embed CAB into MSI (makecab runs in cwd, so switch to stage temporarily)
        old_cwd = os.getcwd()
        os.chdir(stage)
        try:
            cab.commit(db)
        finally:
            os.chdir(old_cwd)
        db.Commit()
        db.Close()
        del db
    finally:
        shutil.rmtree(stage, ignore_errors=True)

    # Verify MSI opens cleanly and all Directory references are valid
    verify_db = msilib.OpenDatabase(str(msi_path), msilib.MSIDBOPEN_READONLY)
    def query_col(sql: str) -> list[str]:
        v = verify_db.OpenView(sql)
        v.Execute(None)
        out = []
        while True:
            r = v.Fetch()
            if not r:
                break
            out.append(r.GetString(1))
        v.Close()
        return out

    dirs = set(query_col("SELECT Directory FROM Directory"))
    for req in ("TARGETDIR", "LocalAppDataFolder", "INSTALLFOLDER", "ProgramMenuFolder", "ApplicationProgramsFolder"):
        assert req in dirs, f"Missing Directory {req}: {dirs}"
    for tbl, col in [("Feature", "Directory_"), ("Component", "Directory_"), ("Shortcut", "Directory_"), ("RemoveFile", "DirProperty")]:
        for val in query_col(f"SELECT {col} FROM {tbl}"):
            if val:
                assert val in dirs, f"{tbl}.{col} references unknown Directory {val}: {dirs}"
    files = query_col("SELECT FileName FROM File")
    verify_db.Close()
    assert any("RustLive.exe" in f for f in files), f"RustLive.exe missing in MSI: {files}"

    digest = hashlib.sha256(msi_path.read_bytes()).hexdigest()
    (dist_dir / f"{msi_path.name}.sha256").write_text(f"{digest}  {msi_path.name}\n", encoding="ascii")
    print(f"Built {msi_path} ({msi_path.stat().st_size} bytes) with files: {files}")
    return msi_path


if __name__ == "__main__":
    ver = sys.argv[1] if len(sys.argv) > 1 else "0.9.2"
    build_msi(ver, pathlib.Path(__file__).resolve().parent.parent)
