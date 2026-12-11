#!/usr/bin/env python3
"""Extract 100% original in-game sprites from a local install into gitignored .game_data/Textures/.

Standing rule: NEVER commit extracted sprites to git, and NEVER substitute hand-drawn placeholders
for entities that have real artwork in the local game install.
"""

def main() -> int:
    print("Implement engine-specific local asset extraction -> .game_data/Textures/ + index.json")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
