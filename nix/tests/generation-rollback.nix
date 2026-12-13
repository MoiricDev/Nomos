{ pkgs }:

pkgs.testers.runNixOSTest {
  name = "nomos-generation-rollback";

  nodes.node = {
    imports = [ ../modules/deadman-rollback.nix ];

    services.nomos.deadmanRollback = {
      enable = true;
      graceSeconds = 30;
      healthUrl = "http://[::1]:7440/health";
    };
  };

  testScript = ''
    node.wait_for_unit("multi-user.target")

    # Activation script arms the one-shot pending sentinel.
    node.succeed("test -e /run/nomos-switch-pending")
    node.fail("test -e /run/nomos-deadman-attempted")

    # Generated unit must invoke <prev>/bin/switch-to-configuration, never nixos-rebuild.
    unit_cat = node.succeed("systemctl cat nomos-deadman-rollback.service")
    assert "switch-to-configuration" in unit_cat
    assert "nixos-rebuild" not in unit_cat

    # Stage a synthetic previous system generation in /nix/var/nix/profiles.
    node.succeed("""
      mkdir -p /nix/var/nix/profiles /run/prev-gen/bin
      cat > /run/prev-gen/bin/switch-to-configuration <<'EOF'
    #!/bin/sh
    echo "$1" > /run/rollback-invoked
    exit 0
    EOF
      chmod +x /run/prev-gen/bin/switch-to-configuration
      ln -sfn /run/prev-gen /nix/var/nix/profiles/system-1-link
      ln -sfn "$(readlink -f /run/current-system)" /nix/var/nix/profiles/system-2-link
    """)

    # Trigger deadman check while healthUrl is unreachable; verify direct rollback.
    node.succeed("systemctl start nomos-deadman-rollback.service")
    out = node.succeed("cat /run/rollback-invoked").strip()
    assert out == "switch", f"expected 'switch', got {out!r}"
    node.succeed("test -e /run/nomos-deadman-attempted")
    node.fail("test -e /run/nomos-switch-pending")
  '';
}
