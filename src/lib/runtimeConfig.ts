// Shared limits and timing policy. Keep tuning here, outside capture/provider logic.
export const RUNTIME = {
  maxAudioBytes: 50 * 1024 * 1024,
  micStartTimeoutMs: 20_000,
  recorderStopTimeoutMs: 5_000,
  recorderChunkMs: 1_000,
  minRecordingMs: 400,
  silenceRms: 0.015,
  levelSampleMs: 100,
  maxRecordingSec: 600,
  historyPageSize: 30,
} as const;
