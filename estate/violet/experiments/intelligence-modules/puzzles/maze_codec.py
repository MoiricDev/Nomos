"""Decode a released maze path mask into its ordered endpoint-to-endpoint path."""


def neighbors(i, height, width):
    row, col = divmod(i, width)
    for dy, dx in ((-1, 0), (0, -1), (0, 1), (1, 0)):
        y, x = row + dy, col + dx
        if 0 <= y < height and 0 <= x < width:
            yield y * width + x


def ordered_path(marked, start, end, height, width):
    if not {start, end} <= marked:
        return None
    path = [start]
    remaining = marked - {start}
    while path[-1] != end:
        choices = [i for i in neighbors(path[-1], height, width) if i in remaining]
        if len(choices) != 1:
            return None
        path.append(choices[0])
        remaining.remove(choices[0])
    return path if not remaining else None
