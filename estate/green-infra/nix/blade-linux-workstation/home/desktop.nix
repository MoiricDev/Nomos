# GNOME desktop hygiene: LocalSearch scoping & Nautilus responsiveness
{ ... }:
{
  dconf.settings = {
    "org/freedesktop/tracker3/miner/files" = {
      index-recursive-directories = [
        "&DESKTOP"
        "&DOCUMENTS"
        "&MUSIC"
        "&PICTURES"
        "&VIDEOS"
      ];
      index-single-directories = [
        "$HOME"
        "&DOWNLOAD"
      ];
      ignored-directories = [
        "po"
        "CVS"
        "core-dumps"
        "lost+found"
        "target"
        "cargo-target"
        "sccache"
        "swarm-ws"
        "fabrico11y"
        "node_modules"
        "gdrive"
        ".venv"
        "venv"
        "__pycache__"
        "dist"
        "build"
        ".next"
      ];
    };

    "org/gnome/nautilus/preferences" = {
      # Avoid recursive readdir stalls over FUSE mounts and deep project trees
      show-directory-item-counts = "never";
      show-image-thumbnails = "local-only";
      recursive-search = "local-only";
    };
  };
}
