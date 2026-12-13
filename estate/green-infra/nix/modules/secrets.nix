{ config, lib, ... }:

let
  cfg = config.greenInfra.secrets;
in
{
  options.greenInfra.secrets = {
    role = lib.mkOption {
      type = lib.types.enum [ "ctrl" "vcs" "agent-harness" "observability" ];
      description = "Zero-trust secret boundary enforced at Nix evaluation time.";
    };

    allowLlmCredentials = lib.mkOption {
      type = lib.types.bool;
      default = false;
    };

    allowDriveCredentials = lib.mkOption {
      type = lib.types.bool;
      default = false;
    };
  };

  config = {
    # Compile-time NixOS assertions guaranteeing strict secret isolation across nodes.
    assertions = [
      {
        assertion = cfg.allowLlmCredentials -> (cfg.role == "ctrl");
        message = "Zero-trust violation: upstream LLM credentials are permitted ONLY on node-ctrl.";
      }
      {
        assertion = cfg.allowDriveCredentials -> (cfg.role == "vcs");
        message = "Zero-trust violation: Google Drive drive.file credentials are permitted ONLY on node-vcs.";
      }
      {
        assertion = (cfg.role == "agent-harness") -> (!cfg.allowLlmCredentials && !cfg.allowDriveCredentials);
        message = "Zero-trust violation: node-agent-harness MUST hold zero upstream LLM or Drive secrets.";
      }
      {
        assertion = (cfg.role == "observability") -> (!cfg.allowLlmCredentials && !cfg.allowDriveCredentials);
        message = "Zero-trust violation: node-observability MUST hold zero upstream LLM or Drive secrets.";
      }
    ];
  };
}
