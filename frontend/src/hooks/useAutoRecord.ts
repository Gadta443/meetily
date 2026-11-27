import { useEffect, useRef, MutableRefObject } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { appDataDir } from '@tauri-apps/api/path';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingState, RecordingStatus } from '@/contexts/RecordingStateContext';
import { recordingService } from '@/services/recordingService';
import { getProviderCommands } from '@/lib/transcription-model-readiness';

interface AutoRecordStartPayload {
  app: string;
  meetingName: string;
}

async function isTranscriptionModelReady(): Promise<boolean> {
  try {
    const config = await invoke<{ provider?: string } | null>('api_get_transcript_config');
    const commands = getProviderCommands(config?.provider || 'parakeet');
    if (!commands) return false;
    await invoke(commands.initialize);
    return await invoke<boolean>(commands.hasAvailableModels);
  } catch (error) {
    console.error('[AutoRecord] Failed to check transcription model:', error);
    return false;
  }
}

/**
 * Silent call auto-recording. The Rust meeting detector emits `auto-record-start`
 * / `auto-record-stop`; this hook runs the same steps as the Record and Stop
 * buttons (no toasts, modals or navigation of its own). Mount it once at app root.
 *
 * `autoStopRef` is raised while an auto-stop is being post-processed so the
 * caller can generate a summary once the meeting is saved.
 */
export function useAutoRecord(
  handleRecordingStop: (callApi: boolean) => Promise<void>,
  autoStopRef: MutableRefObject<boolean>
) {
  const { clearTranscripts, setMeetingTitle } = useTranscripts();
  const { setIsMeetingActive } = useSidebar();
  const { selectedDevices } = useConfig();
  const { setStatus } = useRecordingState();

  // Listeners are registered once; they read the latest values through this ref.
  const latest = useRef({
    clearTranscripts,
    setMeetingTitle,
    setIsMeetingActive,
    selectedDevices,
    setStatus,
    handleRecordingStop,
  });
  latest.current = {
    clearTranscripts,
    setMeetingTitle,
    setIsMeetingActive,
    selectedDevices,
    setStatus,
    handleRecordingStop,
  };

  // In-flight start / stop; a stop waits for a start still initializing (e.g. slow Bluetooth mic).
  const startRef = useRef<Promise<void> | null>(null);
  const stopBusyRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    const unlisteners: Array<() => void> = [];

    const runStart = async (payload: AutoRecordStartPayload) => {
      try {
        // Never start a second recording (manual one running, or a stop in flight).
        if (await recordingService.isRecording()) return;
        if (!(await isTranscriptionModelReady())) {
          console.warn('[AutoRecord] Transcription model not ready; not auto-recording');
          return;
        }
        const l = latest.current;
        l.setMeetingTitle(payload.meetingName);
        l.setStatus(RecordingStatus.STARTING, 'Initializing recording...');
        await recordingService.startRecordingWithDevices(
          l.selectedDevices?.micDevice || null,
          l.selectedDevices?.systemDevice || null,
          payload.meetingName
        );
        latest.current.clearTranscripts();
        latest.current.setIsMeetingActive(true);
        console.log('[AutoRecord] Recording started for', payload.app, 'call');
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        console.error('[AutoRecord] Failed to start recording:', message);
        latest.current.setStatus(
          message.includes('already in progress') ? RecordingStatus.RECORDING : RecordingStatus.IDLE
        );
      }
    };

    const onStart = (payload: AutoRecordStartPayload) => {
      if (startRef.current) return;
      const pending = runStart(payload).finally(() => {
        startRef.current = null;
      });
      startRef.current = pending;
    };

    const onStop = async () => {
      if (stopBusyRef.current) return;
      stopBusyRef.current = true;
      try {
        if (startRef.current) await startRef.current;
        if (!(await recordingService.isRecording())) return;
        const dataDir = await appDataDir();
        const timestamp = new Date().toISOString().replace(/[:.]/g, '-');
        const savePath = `${dataDir}/recording-${timestamp}.wav`;
        const result = await recordingService.stopRecording(savePath);
        if (result !== 'stopped') return;
        autoStopRef.current = true;
        // Same post-stop flow as the Stop button: wait for transcription, save, etc.
        await latest.current.handleRecordingStop(true);
      } catch (error) {
        console.error('[AutoRecord] Failed to stop recording:', error);
      } finally {
        autoStopRef.current = false;
        stopBusyRef.current = false;
      }
    };

    const register = async () => {
      const unlistenStart = await listen<AutoRecordStartPayload>('auto-record-start', (event) => {
        onStart(event.payload);
      });
      if (cancelled) {
        unlistenStart();
        return;
      }
      unlisteners.push(unlistenStart);

      const unlistenStop = await listen('auto-record-stop', () => {
        void onStop();
      });
      if (cancelled) {
        unlistenStop();
        return;
      }
      unlisteners.push(unlistenStop);
    };

    register().catch((error) => console.error('[AutoRecord] Failed to register listeners:', error));

    return () => {
      cancelled = true;
      unlisteners.forEach((u) => u());
    };
  }, [autoStopRef]);
}
