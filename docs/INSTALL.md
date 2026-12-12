# Installing Caskade

Choose a package from [the latest release](https://github.com/krazyjakee/caskade/releases/latest).
The version in the examples below is a placeholder. Replace `VERSION` with the version you downloaded.
The signatures, checksums, update archives and JSON files are for verification and updates.

## Linux on x86-64

Use a recent desktop distribution. Release builds use Ubuntu 22.04. Choose one format.

### Debian and Ubuntu

In a terminal in the download folder, run

```sh
sudo apt install ./Caskade_VERSION_amd64.deb
```

Keep the `./` so apt installs the local file and resolves its dependencies.
Open **Caskade** from Applications or run `caskade` as your regular user.
If apt cannot find the WebKitGTK 4.1 or AppIndicator dependencies, refresh the package lists or use the AppImage.
For a file conflict with Debian's 7zip on an older release, use the AppImage or a newer fixed deb.

### AppImage

Keep the file in a folder you can write to, such as `~/Applications`. From the download folder run

```sh
mkdir -p ~/Applications
mv Caskade_VERSION_amd64.AppImage ~/Applications/
cd ~/Applications
chmod +x Caskade_VERSION_amd64.AppImage
./Caskade_VERSION_amd64.AppImage
```

Reopen that file to start Caskade again. The updater replaces it in place.
For a FUSE error install your distribution's FUSE 2 compatibility library or use the deb.
For a permission error check the executable bit and move the file to a disk that allows programs to run.

## Windows on x64

On Windows 10 or 11, open `Caskade_VERSION_x64-setup.exe` and follow the prompts.
Setup installs for your account under `%LOCALAPPDATA%\Caskade`.
Start **Caskade** from the Start menu. If a web game or video window fails to open,
check that the Microsoft Edge WebView2 Runtime is installed and rerun setup to repair missing components.

## macOS

Check **Apple menu → About This Mac**. For an Apple chip download `Caskade_VERSION_aarch64.dmg`.
For an Intel processor use `Caskade_VERSION_x64.dmg`. Use a current macOS release.

Open the disk image, drag **Caskade** to **Applications**, wait for the copy to finish,
then eject the image. Open the installed copy from Applications or Spotlight.
If the app cannot update, make sure you launched the copy in a writable Applications folder.
If macOS rejects the download, confirm the architecture and download the signed, notarized DMG again.

## First launch

Choose your language and a writable games folder, then select the sources to scan.
You can skip setup or start it again in **Settings → General**.
To bring in a library from another device, open Caskade on both computers, pair them,
then select the source. Copying game files requires a direct connection.
