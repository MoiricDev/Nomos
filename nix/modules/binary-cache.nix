{ config, lib, ... }:

let
  cfg = config.services.nomos.binaryCache;
in
{
  options.services.nomos.binaryCache = {
    enable = lib.mkEnableOption "Nomos parameterized GCS binary cache substituter configuration";

    substituters = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "gs://example-nomos-cache" ];
      description = "Binary cache substituter URLs (such as gs://<bucket>) added to nix.settings.substituters.";
    };

    trustedPublicKeys = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "nomos-cache-1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=" ];
      description = "Public signing keys added to nix.settings.trusted-public-keys.";
    };

    netrcFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Optional runtime path to a netrc credential file for private binary cache access.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = cfg.substituters != [ ];
        message = "services.nomos.binaryCache.substituters must be non-empty when enabled.";
      }
      {
        assertion = cfg.trustedPublicKeys != [ ];
        message = "services.nomos.binaryCache.trustedPublicKeys must be non-empty when enabled.";
      }
    ];

    nix.settings = {
      substituters = cfg.substituters;
      trusted-public-keys = cfg.trustedPublicKeys;
    } // lib.optionalAttrs (cfg.netrcFile != null) {
      netrc-file = toString cfg.netrcFile;
    };
  };
}
