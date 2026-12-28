# SD card

With a micro SD card in the slot, plugins and their settings are kept in `/plugins` on it (`<id>.lua`, `<id>.json`), without one in the display. The card can be inserted or removed at any time.

- **A card without a FAT file system is erased and formatted without asking.** That includes exFAT, which cards over 32 GB are sold with.
- A card without `/plugins` gets a copy of what is in the display. Other files stay untouched.
- Changes made with a card are only on the card; without it the display shows what it had before.
- Tokens and passwords in plugin settings are readable on the card.
- Plugins may have 128 KB instead of 32 KB. Lua's 80 KB of memory stays the limit for what they do.
