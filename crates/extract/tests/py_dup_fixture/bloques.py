def procesa(items):
    total = 0
    for x in items:
        if x > 0:
            total += x
    else:
        total = 0
    while total > 100:
        total -= 1
    try:
        v = int(total)
    except ValueError:
        v = 0
    with open("f") as fh:
        v = fh.read()
    return v


def solo_doc():
    """Nothing else here."""
