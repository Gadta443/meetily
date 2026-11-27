import { invoke } from '@tauri-apps/api/core';
import type { Transcript } from '@/types';
import {
  detectAndCacheSummaryLanguage,
  readCachedDetectedSummaryLanguage,
  readMeetingSummaryLanguage,
} from '@/lib/summary-language-preferences';

const DEFAULT_TEMPLATE_ID = 'standard_meeting';

interface SavedModelConfig {
  provider: string | null;
  model: string;
}

async function loadModelConfig(): Promise<SavedModelConfig | null> {
  const data = await invoke<any>('api_get_model_config', {});
  if (!data || data.provider === null || data.provider === undefined) return null;
  if (data.provider === 'custom-openai') {
    const custom = await invoke<any>('api_get_custom_openai_config').catch(() => null);
    if (custom?.model) data.model = custom.model;
  }
  if (!data.model) return null;
  return { provider: data.provider, model: data.model };
}

async function fetchAllTranscripts(meetingId: string): Promise<Transcript[]> {
  const first = await invoke<{ transcripts: Transcript[]; total_count: number }>(
    'api_get_meeting_transcripts',
    { meetingId, limit: 1, offset: 0 }
  );
  if (!first.total_count) return [];
  const all = await invoke<{ transcripts: Transcript[] }>('api_get_meeting_transcripts', {
    meetingId,
    limit: first.total_count,
    offset: 0,
  });
  return all.transcripts;
}

function formatTime(seconds: number | undefined, fallback: string): string {
  if (seconds === undefined) return fallback;
  const total = Math.floor(seconds);
  return `[${Math.floor(total / 60).toString().padStart(2, '0')}:${(total % 60).toString().padStart(2, '0')}]`;
}

async function resolveSummaryLanguage(meetingId: string, texts: string[]): Promise<string | null> {
  try {
    const perMeeting = await readMeetingSummaryLanguage(meetingId);
    if (perMeeting.language) return perMeeting.language;
  } catch (err) {
    console.warn('[AutoSummary] Failed to read meeting summary language:', err);
  }
  try {
    const cached = await readCachedDetectedSummaryLanguage(meetingId);
    if (cached) return cached;
  } catch (err) {
    console.warn('[AutoSummary] Failed to read cached summary language:', err);
  }
  try {
    return (await detectAndCacheSummaryLanguage(meetingId, texts)).language;
  } catch (err) {
    console.warn('[AutoSummary] Failed to detect summary language:', err);
    return null;
  }
}

/**
 * Headless equivalent of the meeting-details "Generate summary" action, using the
 * default template and the configured provider. The Rust side runs the job and
 * persists the result; the meeting-details page picks it up via api_get_summary.
 * Silent: errors are only logged.
 */
export async function generateDefaultSummary(meetingId: string): Promise<void> {
  try {
    const config = await loadModelConfig();
    if (!config) {
      console.warn('[AutoSummary] No summary model configured; skipping');
      return;
    }
    const transcripts = await fetchAllTranscripts(meetingId);
    if (transcripts.length === 0) {
      console.warn('[AutoSummary] No transcripts saved; skipping');
      return;
    }
    const transcriptText = transcripts
      .map((t) =>
        `${formatTime(t.audio_start_time, t.timestamp)} ${t.speaker === 'mic' ? 'Me: ' : t.speaker === 'system' ? 'Others: ' : ''}${t.text}`
      )
      .join('\n');
    const summaryLanguage = await resolveSummaryLanguage(meetingId, transcripts.map((t) => t.text));

    await invoke('api_process_transcript', {
      text: transcriptText,
      model: config.provider,
      modelName: config.model,
      meetingId,
      chunkSize: 40000,
      overlap: 1000,
      customPrompt: '',
      templateId: DEFAULT_TEMPLATE_ID,
      summaryLanguage,
    });
    console.log('[AutoSummary] Summary generation started for', meetingId);
  } catch (error) {
    console.error('[AutoSummary] Failed to start summary generation:', error);
  }
}
