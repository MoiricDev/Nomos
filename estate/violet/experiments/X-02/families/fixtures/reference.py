def reference_step(mechanism, limit, shifted, state, action):
    visible, hidden = state
    if mechanism == "reservoir":
        reverse_flag = hidden
        if action == "reverse":
            return (visible, 1 - reverse_flag)
        if action not in ("raise", "take"):
            raise ValueError("unknown action")
        delta = 1 if action == "raise" else -(2 if shifted else 1)
        if reverse_flag:
            delta = -delta
        return (min(limit, max(0, visible + delta)), reverse_flag)
    if mechanism == "escrow":
        pending = hidden
        if action == "deposit":
            return (visible, min(2, pending + 1))
        if action == "cancel":
            return (visible, 0)
        if action == "commit":
            total = visible + pending
            if shifted and total > limit:
                return (visible, pending)
            return (min(limit, total), 0)
        raise ValueError("unknown action")
    if mechanism == "rotor":
        position, speed = visible, hidden
        ring = limit + 1
        if action == "brake":
            return (position, 0)
        if action == "coast":
            return ((position + speed) % ring, speed)
        if action == "turn":
            if shifted:
                return ((position + speed) % ring, (speed + 1) % 3)
            new_speed = (speed + 1) % 3
            return ((position + new_speed) % ring, new_speed)
        raise ValueError("unknown action")
    raise ValueError("unknown mechanism")
