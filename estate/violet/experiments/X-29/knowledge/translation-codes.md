# What a SONAR sentence vector carries into the decoder

On eight FLORES-200 English-to-French devtest sentences the released SONAR pipeline scored 68.55 corpus chrF++, a character- and word-overlap metric. Shuffling which of the eight sentence vectors entered the French decoder reduced that score to 15.69. Restoring the original vector order reproduced all eight original translation strings. The dedicated Marian English-to-French model scored 74.48 on the same sentences.

This intervention shows that, for this decoder and these sentences, the pairing between the sentence and its vector carried information used in translation. It leaves open whether another Violet module could read the same vector or recover exact symbolic relations. [Matched native readout and scores](../sonar/runs/native-v1/README.md)
