These frozen packs came from the original application converter before the SDK migration.
Both contain two synthetic mono Opus clips of silence (40 and 80 ms, generated with
FFmpeg at 48 kHz) for 空 / そら. Birch is the default. Willow is the second choice.
The WebM files are the original inputs for byte comparisons. Keep these files fixed
when changing the writer so a matching reader bug cannot hide a regression.
