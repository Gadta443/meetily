/**
 * Action Items Service
 *
 * Typed wrapper around the master action list Tauri commands.
 */

import { invoke } from '@tauri-apps/api/core';

export type ActionItemStatus = 'open' | 'done' | 'dismissed';

export interface ActionItem {
  id: string;
  meeting_id: string | null;
  meeting_title: string | null;
  /** YYYY-MM-DD */
  meeting_date: string | null;
  mine: boolean;
  owner: string | null;
  task: string;
  due_text: string | null;
  /** YYYY-MM-DD */
  due_date: string | null;
  quote: string | null;
  quote_time: string | null;
  flagged: boolean;
  source: 'notes' | 'manual';
  status: ActionItemStatus;
  done_at: string | null;
  created_at: string;
}

/** Event emitted by the backend whenever the list changed. */
export const ACTION_ITEMS_CHANGED_EVENT = 'action-items-changed';

export class ActionItemsService {
  async list(): Promise<ActionItem[]> {
    return invoke<ActionItem[]>('action_items_list');
  }

  async setStatus(id: string, status: ActionItemStatus): Promise<void> {
    await invoke('action_item_set_status', { id, status });
  }

  /** Adds Ray's own to-do. Returns the new id. */
  async add(task: string, dueText?: string): Promise<string> {
    return invoke<string>('action_item_add', { task, dueText: dueText ?? null });
  }

  /** `dueText`: undefined = unchanged, '' = clear. */
  async update(
    id: string,
    changes: { task?: string; dueText?: string; mine?: boolean }
  ): Promise<void> {
    await invoke('action_item_update', {
      id,
      task: changes.task ?? null,
      dueText: changes.dueText ?? null,
      mine: changes.mine ?? null,
    });
  }

  async remove(id: string): Promise<void> {
    await invoke('action_item_delete', { id });
  }
}

export const actionItemsService = new ActionItemsService();
