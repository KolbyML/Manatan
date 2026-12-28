# Manatan pronunciation packs, version 2

[Build a pack and use the CLI](../../crates/manatan-audio-sdk/README.md)

Integers in binary records are unsigned little-endian. All offsets are absolute
byte positions unless marked relative. End offsets are exclusive. JSON and
lookup keys use UTF-8 without normalization. JSONL records end in LF.

## Header and sections

The 72-byte header begins with ASCII `MNAUDIO`, a single byte 2, and the
16 UUID bytes in canonical order. Six consecutive u64 values at byte 24
give the following section ends in order. Each section begins where the
previous section ended, starting at byte 72.

| Section | Encoding |
| --- | --- |
| Dictionary | Optional Zstandard dictionary, at most 128 KiB |
| Clip directory | One 16-byte record per zero-based clip ID |
| Default lookup | One 12-byte record per key, sorted by key bytes |
| Keys | Concatenated key bytes, at most 2³² − 1 bytes |
| Payload | WebM clips, stored raw or independently compressed |
| Metadata | Zstandard-compressed JSONL |

Clip records contain (offset u64, stored length u32, decoded length u32).
Lengths must be positive and the decoded length at most 8 MiB. Equal lengths
mean raw bytes. A shorter stored length means one Zstandard frame using the
pack dictionary. The decoded bytes begin with the EBML magic 1A 45 DF A3.

Lookup records contain (offset relative to keys u32, length u32, clip ID u32).
A key is at most 64 KiB. ID 0xffffffff indicates a missing recording.
Expression keys are `e` + expression, reading keys are `r` + reading, and
pair overrides are `p` + decimal expression byte length + `:` + expression +
reading. For example, the pair key for 雪 and ゆき is `p3:雪ゆき`.
When a nonempty reading has an indexed key, prefer its pair override and
otherwise use that reading's ID. When the reading key is absent, use the
expression key. A selected missing ID returns no result.

Metadata stores entries followed by clips in original row order within each
group. Row IDs are signed SQLite integers. Reading, speaker and label may be
null. Clip IDs follow clip record order starting at zero, independent of row ID.
Each decoded line including LF is at most 256 KiB. Use compact JSON.

```json
["entry",1,"雪","ゆき","Winter","A",null,"snow.webm"]
["clip",1,"snow.webm","Winter"]
```

## Recording indexes and footer

After metadata, write expression blocks then reading blocks. Each block is
an independent Zstandard frame without the clip dictionary. Both compressed
and decoded lengths are at most 8 MiB. The writer targets 96 KiB of decoded
data and never splits a key across blocks.

Join entries to clips by (source, file). For each index skip empty or null
keys, sort by key bytes then entry order, and write one JSON array per line.
The fields are key, reading (null in the reading index), clip ID, source,
speaker, label. For the example above the two records are

```json
["雪","ゆき",0,"Winter","A",null]
["ゆき",null,0,"Winter","A",null]
```

Append an uncompressed JSON object of at most 2 MiB. Its `terms` and
`readings` arrays hold one tuple per block in order, each containing
[first key, absolute offset, compressed byte count, decoded byte count].
Its `sources` array holds distinct clip source strings in UTF-8 byte order.
End the file with ASCII `MNAIDX02` followed by the directory start as u64.

For lookup, choose the last block whose first key is at most the requested
key. Return exact expression matches, falling back to reading matches only
when no expression matches. If any expression match has the requested
nonempty reading, keep only those matches.

Version 1 has version byte 1 and ends immediately after metadata. Upgrading
changes the version byte and appends both indexes, the directory and footer.
The UUID, original section offsets and stored payload bytes remain unchanged.
