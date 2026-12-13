# X-16 v1.1 fit-lock replay

For all ten development ranker configurations, the independently replayed fit identity binds the registered arm, seed 11, ridge, input path and model-output path. Fixed and public-example controls bind the release's empty training artifact; all eight remaining configurations bind the release's training-label artifact. Training-input hashes, fit binary, fit output, model, predictions, timing and public input hashes matched. The check also repeated ranking and public-precedence validation.

This verifies recorded artifact and invocation identities. It relies on the runner's separate evidence that the hashed input was the read-only file actually mounted during each fit.
