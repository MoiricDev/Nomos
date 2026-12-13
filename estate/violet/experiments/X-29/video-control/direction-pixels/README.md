# Signed pixel motion

This untrained comparison estimates the net vertical direction of local
motion in the same RGB samples as the action-head comparison.

It accepts the candidate input directory and the expected SHA-256 of
its typed clips.json manifest. Each row gives the ID, width, height,
frame count and packed RGB SHA-256. The reader requires 16 exact RGB24
frames in a regular ID.rgb file and verifies its extent and digest
before releasing predictions. Standard output is JSONL with one row
per clip and condition in manifest order. Each row records the source
frame schedule and the source and transformed RGB hashes.

Each frame is reduced to grayscale with integer weights 77, 150 and
29 over 256 and box averaged over nonoverlapping 4 by 4 tiles. Edge
tiles average their available pixels. Downsampling gives a one-pixel
motion step of four source pixels while suppressing high-frequency
pixel differences.

Every seven reduced pixels, the matcher takes a 7 by 7 patch whose
full search fits inside the image. It rejects patches with mean
absolute deviation below 8 grayscale levels. It minimizes summed
absolute difference over horizontal offsets -4 through 4 and vertical
offsets -6 through 6. The vertical window covers up to 24 source pixels
of displacement while the horizontal window allows diagonal motion.
A match contributes one vote for its vertical sign if all of the
following hold.

- Its vertical displacement is nonzero and at least half its
  horizontal magnitude.
- Its mean absolute error is at most 18 grayscale levels.
- Its mean absolute error improves on the stationary match by at
  least 3 grayscale levels and by at least 20 percent.
- Every alternative outside the nearest one-pixel neighborhood of
  its offset has higher mean absolute error by at least one grayscale
  level and at least 10 percent of the best match error.

The texture, error, improvement and uniqueness gates discard weak,
stationary and ambiguous matches. The two matching passes for each
adjacent pair run in opposite directions. The second pass's signs are
flipped into the first pass's frame order and both sets of votes are
pooled. Ordered, reversed and interior_scrambled schedules each pool
their 15 adjacent-pair counts. Exact reversal swaps the vote totals.
Interior_scrambled reverses 14 interior frames and introduces two
long-gap transitions at the fixed endpoints.

The score is (down_votes - up_votes) / (down_votes + up_votes), or zero
with no votes. Direction is 43 for a positive score, 45 for a negative
score, and null for a tie. The counts expose the amount of support
behind the score. Foreground and camera motion can both vote, and
slow or large displacements can escape the search.
