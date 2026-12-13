# Watching a YouTube release from a publisher file

Use the YouTube video ID to identify the source and the publisher's downloadable audiovisual edition as the input. A creator-supplied copy and a file exported from the uploader's own YouTube Studio also work. Store the copied file and manifest outside the checkout. The source URL should be the publisher's public page.

From the Violet checkout, register the local file alongside its manifest.

```sh
python3 -B experiments/X-30/media/media.py register YOUTUBE_VIDEO_ID /path/to/video.mp4 \
  'https://publisher.example/episode' 'Publisher-provided download for local analysis' \
  /path/to/source.json
```

Registration checks for playable video and audio streams, records SHA-256 and leaves the source file in place. The manifest remains a record of the supplied identity and provenance. When staging this source, add `--intake` and follow the [observation and journal commands](README.md#run-path) to produce a timeline. The timeline contains timestamped model proposals. For temporal analysis, supply an explicit list of window IDs to `observe --anchors`. The intake option keeps its observations outside the fixed X-30 grading roster.

## Publisher and YouTube references

- NASA Goddard published a complete audiovisual file of *Visualizing the 2017 All-American Eclipse* alongside its YouTube release. The low-resolution edition has 480 × 272 video and AAC narration. [NASA publisher page](https://svs.gsfc.nasa.gov/12117/) · [Creator's YouTube release](https://www.youtube.com/watch?v=ASuup2AEvMw)
- An uploader can provide an MP4 exported from their own channel. [YouTube Studio export instructions](https://support.google.com/youtube/answer/56100)
- The three original creator films were subsequently enrolled and independently scored in the four-arm X-31 comparison. [Full-film evidence](../disposition.md#full-creator-films)

## Verified intake

Violet sampled the full 79.814-second NASA edition across three consecutive windows. Eight of eight audio chunks produced speech reports, and all three windows produced image descriptions and ordered/reversed clip diagnostics. A fresh process replayed and exported 11 observations and five provisional claims. A manual check of the first contact sheet found that the image description misidentified the Earth–Moon–Sun animation as a space shuttle. The narration report identified a total eclipse and the Moon's shadow. This demonstration measures pipeline delivery and journal integrity.

The publisher file SHA-256 is `017777a9ad6985c6b760ac0fb1ea2d0e8bb17e0d0ce5557b9062b84fa6bf18f4`. The source is the low-resolution MP4 linked on NASA's page. The model outputs and timeline were sealed under `media-youtube-nasa-01`. The batch's final export used an unsupported command name. The follow-up run `media-youtube-nasa-journal-01` exported the existing journal with the supported command and verified the full provenance chain. The exported event stream has SHA-256 `454b90b032b4418d4148517dc4c61a7581465e1094ffaf6f9d568c3ef8b508d7`.
