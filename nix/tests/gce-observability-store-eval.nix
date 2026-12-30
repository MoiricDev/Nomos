{ nixpkgs }:

let
  lib = nixpkgs.lib;
  storeModule = import ../modules/fabrico11y-cloud-store.nix;
  archetypeModule = import ../archetypes/gce-observability-store.nix;

  evalStoreCfg =
    extra:
    (lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        storeModule
        {
          system.stateVersion = "26.11";
          fileSystems."/" = {
            device = "/dev/disk/by-label/nixos";
            fsType = "ext4";
          };
          boot.loader.grub.enable = false;
        }
        extra
      ];
    }).config;

  evalArchetypeCfg =
    extra:
    (lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        archetypeModule
        {
          networking.hostName = "nomos-fabrico11y-01";
          fileSystems."/" = {
            device = "/dev/disk/by-label/nixos";
            fsType = "ext4";
          };
          boot.loader.grub.enable = false;
        }
        extra
      ];
    }).config;

  failedAssertions = cfg: builtins.filter (a: !a.assertion) cfg.assertions;

  dummyPkg = nixpkgs.legacyPackages.x86_64-linux.runCommand "dummy-fabrico11y" { } ''
    mkdir -p $out/bin
    printf '#!/bin/sh\nexit 0\n' > $out/bin/fabric-server
    printf '#!/bin/sh\nexit 0\n' > $out/bin/spindle
    chmod +x $out/bin/fabric-server $out/bin/spindle
  '';

  baseOrigins = [
    {
      originId = "g15-01";
      credentialFile = "/var/lib/fabrico11y/credentials/g15-01.tok";
    }
    {
      originId = "blade";
      credentialFile = "/var/lib/fabrico11y/credentials/blade.tok";
    }
    {
      originId = "colab-moirai";
      credentialFile = "/var/lib/fabrico11y/credentials/colab-moirai.tok";
    }
  ];

  validLoopback = evalStoreCfg {
    services.nomos.fabrico11yCloudStore = {
      enable = true;
      package = dummyPkg;
      listenAddress = "127.0.0.1";
      port = 17440;
      maxConnections = 32;
      readerCredentialFile = "/var/lib/fabrico11y/credentials/reader.tok";
      enrolledOrigins = baseOrigins;
      spindleSelf = {
        enable = true;
        package = dummyPkg;
        originIds = [ "blade" ];
      };
      gcsSnapshotBackup.enable = true;
    };
  };

  validUla = evalStoreCfg {
    services.nomos.fabrico11yCloudStore = {
      enable = true;
      package = dummyPkg;
      listenAddress = "fd4e:6f6d:6f73:1::11";
      port = 17440;
      maxConnections = 16;
      enrolledOrigins = baseOrigins;
    };
  };

  validArchetype = evalArchetypeCfg {
    services.nomos.archetypes.gceObservabilityStore = {
      enable = true;
      fabricPackage = dummyPkg;
      spindlePackage = dummyPkg;
      listenOnWireguardUla = true;
    };
    services.nomos.mesh.peers = [
      {
        publicKey = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=";
        allowedIPs = [ "fd4e:6f6d:6f73::1/128" ];
      }
    ];
  };

  badDataDirs = map (
    dataDir:
    evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        inherit dataDir;
        enrolledOrigins = baseOrigins;
      };
    }
  ) [
    "/tmp/fabrico11y"
    "/var/tmp/fabrico11y"
    "/dev/shm/fabrico11y"
    "/run/shm/fabrico11y"
    "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-fabrico11y"
    "var/lib/fabrico11y"
    "/var/lib/../tmp/fabrico11y"
    "/opt/fabrico11y"
  ];

  badReaderCredConfigs = map (
    readerCredentialFile:
    evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        inherit readerCredentialFile;
        enrolledOrigins = baseOrigins;
      };
    }
  ) [
    "/tmp/reader.tok"
    "/dev/shm/reader.tok"
    "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-reader.tok"
    "credentials/reader.tok"
    "Bearer inline-reader-secret"
    "/var/lib/fabrico11y/credentials/blade.tok"
  ];

  badMountConfigs = [
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        persistentDiskFsType = "tmpfs";
        enrolledOrigins = baseOrigins;
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        detachedPersistentDisk = false;
        enrolledOrigins = baseOrigins;
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        quotaBytes = 0;
        enrolledOrigins = baseOrigins;
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        projectionQuotaBytes = 0;
        enrolledOrigins = baseOrigins;
      };
    })
  ];

  badConnectionAndLifecycle = [
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        maxConnections = 0;
        enrolledOrigins = baseOrigins;
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        maxConnections = 33;
        enrolledOrigins = baseOrigins;
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        spotTerminationAction = "DELETE";
        enrolledOrigins = baseOrigins;
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        autoDeleteDataDisk = true;
        enrolledOrigins = baseOrigins;
      };
    })
  ];

  badListeners = map (
    listenAddress:
    evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        inherit listenAddress;
        enrolledOrigins = baseOrigins;
      };
    }
  ) [
    "0.0.0.0"
    "::"
    "203.0.113.10"
    "fd00::1"
    "fd4e:6f6d:6f74::1"
  ];

  badOrigins = [
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        enrolledOrigins = [ ];
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        enrolledOrigins = [
          {
            originId = "blade";
            credentialFile = "/etc/nomos/a.tok";
          }
          {
            originId = "blade";
            credentialFile = "/etc/nomos/b.tok";
          }
        ];
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        enrolledOrigins = [
          {
            originId = "blade";
            credentialFile = "/etc/nomos/shared.tok";
          }
          {
            originId = "g15-01";
            credentialFile = "/etc/nomos/shared.tok";
          }
        ];
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        enrolledOrigins = [
          {
            originId = "blade";
            credentialFile = "/tmp/blade.tok";
          }
        ];
      };
    })
    (evalStoreCfg {
      services.nomos.fabrico11yCloudStore = {
        enable = true;
        enrolledOrigins = [
          {
            originId = "blade";
            credentialFile = "Bearer inline-secret-token";
          }
        ];
      };
    })
  ];

  svc = validLoopback.systemd.services.nomos-fabrico11y-store;
  renderedServerJson = builtins.fromJSON validLoopback.environment.etc."nomos/fabrico11y-server.json".text;
in
assert failedAssertions validLoopback == [ ];
assert failedAssertions validUla == [ ];
assert failedAssertions validArchetype == [ ];
assert validArchetype.system.stateVersion == "26.11";
assert lib.hasPrefix "26.11" validArchetype.system.nixos.release;
assert validArchetype.boot.kernelPackages.kernel.version == "7.3.11";
assert builtins.elem "sd_mod" validArchetype.boot.initrd.availableKernelModules;
assert builtins.elem "virtio_scsi" validArchetype.boot.initrd.availableKernelModules;
assert builtins.all (c: failedAssertions c != [ ]) badDataDirs;
assert builtins.all (c: failedAssertions c != [ ]) badReaderCredConfigs;
assert builtins.all (c: failedAssertions c != [ ]) badMountConfigs;
assert builtins.all (c: failedAssertions c != [ ]) badConnectionAndLifecycle;
assert builtins.all (c: failedAssertions c != [ ]) badListeners;
assert builtins.all (c: failedAssertions c != [ ]) badOrigins;
assert validLoopback.fileSystems."/var/lib/fabrico11y".device == "/dev/disk/by-id/google-fabrico11y-canonical-01";
assert validLoopback.fileSystems."/var/lib/fabrico11y".fsType == "ext4";
assert builtins.elem "lazytime" validLoopback.fileSystems."/var/lib/fabrico11y".options;
assert builtins.elem "noatime" validLoopback.fileSystems."/var/lib/fabrico11y".options;
assert validArchetype.services.nomos.kernelLtsTuning.enable == true;
assert validArchetype.zramSwap.enable == true;
assert validArchetype.boot.kernel.sysctl."vm.page-cluster" == 0;
assert validArchetype.hardware.ksm.enable == false;
assert validLoopback.systemd.services.nomos-fabrico11y-zstd-snapshot.serviceConfig.CPUWeight == 50;
assert validLoopback.systemd.services.nomos-fabrico11y-zstd-snapshot.serviceConfig.CPUSchedulingPolicy == "idle";
assert validLoopback.systemd.services.nomos-fabrico11y-zstd-snapshot.serviceConfig.IOSchedulingClass == "idle";
assert (
  failedAssertions (
    evalArchetypeCfg {
      services.nomos.archetypes.gceObservabilityStore.enable = true;
      fileSystems."/var/lib/fabrico11y".options = lib.mkForce [ "data=journal" ];
    }
  )
) != [ ];
assert (
  failedAssertions (
    evalArchetypeCfg {
      services.nomos.archetypes.gceObservabilityStore.enable = true;
      services.nomos.inferenceDataplane.enable = true;
      services.nomos.kernelLtsTuning.enableArchivalBtrfsDiagnostics = true;
    }
  )
) != [ ];
assert (
  failedAssertions (
    evalArchetypeCfg {
      services.nomos.archetypes.gceObservabilityStore.enable = true;
      services.nomos.kernelLtsTuning.schedExt.enable = true;
      services.nomos.deadmanRollback.enable = false;
    }
  )
) != [ ];
assert (
  failedAssertions (
    evalArchetypeCfg {
      services.nomos.archetypes.gceObservabilityStore.enable = true;
      services.nomos.inferenceDataplane = {
        enable = true;
        dataplaneMountPath = "/var/lib/nomos/dataplane";
      };
      fileSystems."/var/lib/nomos/dataplane" = {
        device = "/dev/nvme1n1";
        fsType = "ext4";
        options = [ "data=journal" ];
      };
    }
  )
) != [ ];
assert (
  (builtins.fromJSON (
    evalArchetypeCfg {
      services.nomos.archetypes.gceObservabilityStore.enable = true;
      services.nomos.inferenceDataplane = {
        enable = true;
        nvmeDeviceClass = "gce-pd-nvme";
      };
    }
  ).environment.etc."nomos/inference-dataplane.json".text).iopoll_allowed == false
);
assert (
  (builtins.fromJSON (
    evalArchetypeCfg {
      services.nomos.archetypes.gceObservabilityStore.enable = true;
      services.nomos.inferenceDataplane = {
        enable = true;
        nvmeDeviceClass = "gce-local-ssd";
      };
    }
  ).environment.etc."nomos/inference-dataplane.json".text).iopoll_allowed == true
);
assert lib.hasInfix "nvme_card-pd" (
  evalArchetypeCfg {
    services.nomos.archetypes.gceObservabilityStore.enable = true;
    services.nomos.inferenceDataplane.enable = true;
  }
).services.udev.extraRules;
assert (
  evalArchetypeCfg {
    services.nomos.archetypes.gceObservabilityStore.enable = true;
    services.nomos.binaryCache = {
      enable = true;
      substituters = [ "http://[::1]:7441" ];
      trustedPublicKeys = [ "nomos-cache-1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=" ];
    };
  }
).nix.settings.http3 == true;
assert validArchetype.networking.wireguard.interfaces.wg-nomos.mtu == 1340;
assert svc.unitConfig.RequiresMountsFor == [ "/var/lib/fabrico11y" ];
assert svc.serviceConfig.User == "fabrico11y";
assert svc.serviceConfig.Group == "fabrico11y";
assert svc.serviceConfig.LimitNOFILE == 65536;
assert svc.serviceConfig.MemoryMax == "4G";
assert builtins.elem "FABRIC_SELF_TELEMETRY_ORIGINS=blade" svc.serviceConfig.Environment;
assert builtins.elem "CLOUDSDK_CONFIG=/var/lib/fabrico11y/scratch/gcloud-config" validLoopback.systemd.services.nomos-fabrico11y-zstd-snapshot.serviceConfig.Environment;
assert svc.serviceConfig.TasksMax == 128;
assert svc.serviceConfig.ProtectSystem == "strict";
assert svc.serviceConfig.NoNewPrivileges == true;
assert lib.hasSuffix "/bin/fabric-server serve /etc/nomos/fabrico11y-server.json" svc.serviceConfig.ExecStart;
assert renderedServerJson.listen == "127.0.0.1:17440";
assert renderedServerJson.storage == "/var/lib/fabrico11y/canonical";
assert renderedServerJson.projection == "/var/lib/fabrico11y/projection";
assert renderedServerJson.quota_bytes == 17179869184;
assert renderedServerJson.projection_quota_bytes == 17179869184;
assert renderedServerJson.reader_credential_file == "/var/lib/fabrico11y/credentials/reader.tok";
assert renderedServerJson.engine_endpoint == null;
assert renderedServerJson.max_connections == 32;
assert (builtins.elemAt renderedServerJson.nodes 0).origin == "blade";
assert (builtins.elemAt renderedServerJson.nodes 0).credential_file == "/var/lib/fabrico11y/credentials/blade.tok";
assert builtins.length validArchetype.services.nomos.fabrico11yCloudStore.enrolledOrigins == 7;
true
