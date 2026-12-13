(({id, windows, width, height}) => {
  const player = document.querySelector('#movie_player');
  const video = player?.querySelector('video');
  if (!video?.requestVideoFrameCallback) throw new Error('video element unavailable');
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext('2d', { alpha: false });
  const targets = windows.flatMap(([lo, hi], index) => {
    const length = hi - lo;
    const center = (lo + hi) / 2;
    const stills = [1, 3, 5, 7].map(n => [lo + length*n/8, 'still', n]);
    const movie = length >= 2100 ? Array.from({length:16}, (_, n) =>
      [center + (n - 7.5)*125, 'clip', n]) : [];
    return [...stills, ...movie].map(([target, kind, order]) =>
      ({index, target, kind, order})).sort((a, b) => a.target - b.target);
  });
  const frames = [];
  const anchors = [];
  const events = [];
  let next = 0;
  let lastClock = -Infinity;
  let failed = null;
  let frameHandle;
  const snapshot = () => ({
    unix_ms: performance.timeOrigin + performance.now(),
    media_ms: video.currentTime * 1000,
    id: player.getVideoData?.()?.video_id,
    ad: player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting'),
    state: player.getPlayerState?.(),
    rate: video.playbackRate,
    seeking: video.seeking,
    paused: video.paused,
    ended: video.ended,
    muted: video.muted || video.volume === 0,
    ready: video.readyState,
    width: video.videoWidth,
    height: video.videoHeight
  });
  const playable = sample => sample.id === id && !sample.ad && sample.state === 1 &&
    sample.rate === 1 && !sample.seeking && !sample.paused && !sample.muted && sample.ready >= 2;
  const tick = (now, metadata) => {
    try {
      const sample = snapshot();
      if (playable(sample)) {
        if (now - lastClock >= 180) {
          anchors.push(sample);
          lastClock = now;
        }
        const stamp = metadata.mediaTime * 1000;
        while (next < targets.length && targets[next].target <= stamp) {
          const row = targets[next++];
          if (stamp - row.target > 110 || !sample.width || !sample.height) {
            frames.push({...row, observed_ms: stamp, error: 'missed rendered target'});
            continue;
          }
          const scale = Math.min(width / sample.width, height / sample.height);
          const sw = Math.round(sample.width * scale);
          const sh = Math.round(sample.height * scale);
          context.fillStyle = '#000';
          context.fillRect(0, 0, width, height);
          context.drawImage(video, Math.floor((width-sw)/2), Math.floor((height-sh)/2), sw, sh);
          frames.push({...row, observed_ms: stamp, unix_ms: sample.unix_ms,
            presented_frames: metadata.presentedFrames,
            image: canvas.toDataURL('image/png').split(',')[1]});
        }
      }
    } catch (error) {
      failed = String(error);
      return;
    }
    frameHandle = video.requestVideoFrameCallback(tick);
  };
  for (const event of ['playing','waiting','stalled','seeking','seeked','ratechange','pause','ended','error']) {
    video.addEventListener(event, () => events.push({event,...snapshot()}));
  }
  frameHandle = video.requestVideoFrameCallback(tick);
  window.violetObserve = {
    drain: () => ({sample:snapshot(), anchors:anchors.splice(0), events:events.splice(0),
      frames:frames.splice(0), failed}),
    stop: () => video.cancelVideoFrameCallback(frameHandle)
  };
})
