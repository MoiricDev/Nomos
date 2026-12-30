{ pkgs }:

pkgs.linux_7_3.override {
  argsOverride = rec {
    version = "7.3.11";
    modDirVersion = version;
    src = pkgs.fetchurl {
      url = "https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-${version}.tar.xz";
      sha256 = "8113b22d40f3b971283e134e5c666b3ad7f3874d9c1e9bbc0356ca3ff6cfc65e";
    };
  };
}
