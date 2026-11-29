'use client';

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import Link from 'next/link';
import { listen, UnlistenFn } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { Check, Info, Plus, X } from 'lucide-react';
import { Input } from '@/components/ui/input';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import {
  ACTION_ITEMS_CHANGED_EVENT,
  ActionItem,
  ActionItemStatus,
  actionItemsService,
} from '@/services/actionItemsService';
import { cn } from '@/lib/utils';

type TabKey = 'mine' | 'others' | 'done';

interface Group {
  key: string;
  title: string;
  danger?: boolean;
  items: ActionItem[];
}

// ---------------------------------------------------------------------------
// Date helpers (all YYYY-MM-DD strings in local time)
// ---------------------------------------------------------------------------

function toIso(d: Date): string {
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${d.getFullYear()}-${m}-${day}`;
}

function fromIso(iso: string): Date {
  const [y, m, d] = iso.split('-').map((p) => parseInt(p, 10));
  return new Date(y, m - 1, d);
}

function formatDay(iso: string): string {
  return fromIso(iso).toLocaleDateString('en-GB', {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
  });
}

function formatShort(iso: string): string {
  return fromIso(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

function sortKey(item: ActionItem): string {
  return item.meeting_date ?? item.created_at.slice(0, 10);
}

function newestMeetingFirst(a: ActionItem, b: ActionItem): number {
  return sortKey(b).localeCompare(sortKey(a));
}

function splitByDue(text: string): { task: string; due?: string } {
  const m = text.match(/^(.+)\s+by\s+(.+)$/i);
  if (m && m[1].trim() && m[2].trim()) {
    return { task: m[1].trim(), due: m[2].trim() };
  }
  return { task: text.trim() };
}

// ---------------------------------------------------------------------------
// Row
// ---------------------------------------------------------------------------

interface RowProps {
  item: ActionItem;
  today: string;
  showOwnerAction: boolean;
  onToggle: (item: ActionItem) => void;
  onRemove: (item: ActionItem) => void;
  onEditTask: (item: ActionItem, task: string) => void;
  onMakeMine: (item: ActionItem) => void;
}

function ActionRow({ item, today, showOwnerAction, onToggle, onRemove, onEditTask, onMakeMine }: RowProps) {
  const [leaving, setLeaving] = useState(false);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(item.task);
  const finished = useRef(false);
  const isDone = item.status === 'done';
  const overdue = !isDone && item.due_date !== null && item.due_date < today;

  const startEdit = () => {
    if (isDone) return;
    finished.current = false;
    setDraft(item.task);
    setEditing(true);
  };

  const commit = () => {
    if (finished.current) return;
    finished.current = true;
    setEditing(false);
    const next = draft.trim();
    if (next && next !== item.task) {
      onEditTask(item, next);
    }
  };

  const cancel = () => {
    finished.current = true;
    setEditing(false);
  };

  const handleToggle = () => {
    if (isDone) {
      onToggle(item);
      return;
    }
    setLeaving(true);
    window.setTimeout(() => onToggle(item), 250);
  };

  const dueLabel = item.due_date ? formatDay(item.due_date) : item.due_text;

  return (
    <div
      className={cn(
        'group flex items-start gap-3 rounded-lg px-3 py-2 transition-opacity duration-200 hover:bg-gray-50',
        leaving && 'opacity-0'
      )}
    >
      <button
        type="button"
        onClick={handleToggle}
        aria-label={isDone ? 'Mark as not done' : 'Mark as done'}
        className={cn(
          'mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full border transition-colors',
          isDone || leaving
            ? 'border-green-500 bg-green-500 text-white'
            : 'border-gray-300 text-transparent hover:border-green-500 hover:text-green-500'
        )}
      >
        <Check className="h-3 w-3" />
      </button>

      <div className="min-w-0 flex-1">
        {editing ? (
          <Input
            autoFocus
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') commit();
              if (e.key === 'Escape') cancel();
            }}
            onBlur={commit}
            className="h-7 text-sm"
          />
        ) : (
          <div
            onClick={startEdit}
            className={cn(
              'text-sm text-gray-900',
              !isDone && 'cursor-text',
              isDone && 'text-gray-500 line-through'
            )}
          >
            {item.task}
          </div>
        )}

        <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-gray-500">
          {dueLabel && (
            <span
              title={item.due_text ?? undefined}
              className={cn(
                'rounded-full px-2 py-0.5',
                overdue ? 'bg-red-50 text-red-700' : 'bg-gray-100 text-gray-700'
              )}
            >
              {dueLabel}
            </span>
          )}
          {item.flagged && (
            <Tooltip>
              <TooltipTrigger asChild>
                <span className="rounded-full bg-amber-50 px-2 py-0.5 text-amber-700">⚠ check</span>
              </TooltipTrigger>
              <TooltipContent>Couldn&apos;t be matched to the transcript; check the notes</TooltipContent>
            </Tooltip>
          )}
          {item.meeting_id ? (
            <Link
              href={`/meeting-details?id=${encodeURIComponent(item.meeting_id)}`}
              className="truncate hover:text-gray-800 hover:underline"
            >
              {item.meeting_title ?? 'Meeting'}
              {item.meeting_date ? ` · ${formatShort(item.meeting_date)}` : ''}
            </Link>
          ) : (
            <span>Added by you</span>
          )}
          {isDone && item.done_at && <span>Done {formatShort(toIso(new Date(item.done_at)))}</span>}
          {item.quote && (
            <Tooltip>
              <TooltipTrigger asChild>
                <span className="inline-flex cursor-help items-center text-gray-400 hover:text-gray-600">
                  <Info className="h-3.5 w-3.5" />
                </span>
              </TooltipTrigger>
              <TooltipContent className="max-w-xs">
                <div>&ldquo;{item.quote}&rdquo;</div>
                {item.quote_time && <div className="mt-1 opacity-70">at {item.quote_time}</div>}
              </TooltipContent>
            </Tooltip>
          )}
        </div>
      </div>

      {showOwnerAction && (
        <button
          type="button"
          onClick={() => onMakeMine(item)}
          className="mt-0.5 shrink-0 rounded-md border border-gray-200 px-2 py-0.5 text-xs text-gray-600 hover:bg-white hover:text-gray-900"
        >
          Mine
        </button>
      )}

      {!isDone && (
        <button
          type="button"
          onClick={() => onRemove(item)}
          aria-label={item.source === 'manual' ? 'Delete to-do' : 'Dismiss action item'}
          title={item.source === 'manual' ? 'Delete' : 'Dismiss'}
          className="mt-0.5 shrink-0 text-gray-300 opacity-0 transition-opacity hover:text-gray-700 group-hover:opacity-100"
        >
          <X className="h-4 w-4" />
        </button>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------

export function ActionList() {
  const [items, setItems] = useState<ActionItem[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [tab, setTab] = useState<TabKey>('mine');
  const [newTask, setNewTask] = useState('');
  const [today, setToday] = useState(() => toIso(new Date()));

  const load = useCallback(async () => {
    try {
      const next = await actionItemsService.list();
      setItems(next);
      setToday(toIso(new Date()));
    } catch (error) {
      console.error('Failed to load action items:', error);
    } finally {
      setLoaded(true);
    }
  }, []);

  useEffect(() => {
    void load();
    const onFocus = () => {
      void load();
    };
    window.addEventListener('focus', onFocus);

    let unlisten: UnlistenFn | undefined;
    let cancelled = false;
    listen(ACTION_ITEMS_CHANGED_EVENT, () => {
      void load();
    })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch((error) => console.error('Failed to listen for action item changes:', error));

    return () => {
      cancelled = true;
      window.removeEventListener('focus', onFocus);
      if (unlisten) unlisten();
    };
  }, [load]);

  const report = useCallback(
    (error: unknown) => {
      toast.error('Could not update the action list', { description: String(error) });
      void load();
    },
    [load]
  );

  const setStatus = useCallback(
    async (id: string, status: ActionItemStatus) => {
      setItems((prev) =>
        prev.map((i) =>
          i.id === id ? { ...i, status, done_at: status === 'done' ? new Date().toISOString() : null } : i
        )
      );
      try {
        await actionItemsService.setStatus(id, status);
      } catch (error) {
        report(error);
      }
    },
    [report]
  );

  const handleToggle = useCallback(
    (item: ActionItem) => {
      if (item.status === 'done') {
        void setStatus(item.id, 'open');
        return;
      }
      void setStatus(item.id, 'done');
      toast('Marked as done', {
        action: { label: 'Undo', onClick: () => void setStatus(item.id, 'open') },
      });
    },
    [setStatus]
  );

  const handleRemove = useCallback(
    async (item: ActionItem) => {
      if (item.source === 'manual') {
        setItems((prev) => prev.filter((i) => i.id !== item.id));
        try {
          await actionItemsService.remove(item.id);
        } catch (error) {
          report(error);
          return;
        }
        toast('To-do deleted', {
          action: {
            label: 'Undo',
            onClick: () => {
              actionItemsService
                .add(item.task, item.due_text ?? undefined)
                .catch((error) => report(error));
            },
          },
        });
      } else {
        void setStatus(item.id, 'dismissed');
        toast('Action item removed', {
          action: { label: 'Undo', onClick: () => void setStatus(item.id, 'open') },
        });
      }
    },
    [report, setStatus]
  );

  const handleEditTask = useCallback(
    async (item: ActionItem, task: string) => {
      setItems((prev) => prev.map((i) => (i.id === item.id ? { ...i, task } : i)));
      try {
        await actionItemsService.update(item.id, { task });
      } catch (error) {
        report(error);
      }
    },
    [report]
  );

  const handleMakeMine = useCallback(
    async (item: ActionItem) => {
      setItems((prev) => prev.map((i) => (i.id === item.id ? { ...i, mine: true } : i)));
      try {
        await actionItemsService.update(item.id, { mine: true });
      } catch (error) {
        report(error);
      }
    },
    [report]
  );

  const handleAdd = useCallback(async () => {
    const text = newTask.trim();
    if (!text) return;
    const { task, due } = splitByDue(text);
    setNewTask('');
    try {
      await actionItemsService.add(task, due);
    } catch (error) {
      setNewTask(text);
      report(error);
    }
  }, [newTask, report]);

  const openItems = useMemo(() => items.filter((i) => i.status === 'open'), [items]);
  const mineOpen = useMemo(() => openItems.filter((i) => i.mine), [openItems]);
  const othersOpen = useMemo(() => openItems.filter((i) => !i.mine), [openItems]);
  const doneItems = useMemo(
    () =>
      items
        .filter((i) => i.status === 'done')
        .sort((a, b) => (b.done_at ?? '').localeCompare(a.done_at ?? '')),
    [items]
  );

  const mineGroups = useMemo<Group[]>(() => {
    const inAWeek = toIso(new Date(fromIso(today).getTime() + 7 * 24 * 60 * 60 * 1000));
    const groups: Group[] = [
      { key: 'overdue', title: 'Overdue', danger: true, items: [] },
      { key: 'today', title: 'Today', items: [] },
      { key: 'week', title: 'Next 7 days', items: [] },
      { key: 'later', title: 'Later', items: [] },
      { key: 'nodate', title: 'No date', items: [] },
    ];
    for (const item of mineOpen) {
      const due = item.due_date;
      if (!due) groups[4].items.push(item);
      else if (due < today) groups[0].items.push(item);
      else if (due === today) groups[1].items.push(item);
      else if (due <= inAWeek) groups[2].items.push(item);
      else groups[3].items.push(item);
    }
    for (const g of groups) g.items.sort(newestMeetingFirst);
    return groups.filter((g) => g.items.length > 0);
  }, [mineOpen, today]);

  const otherGroups = useMemo<Group[]>(() => {
    const byOwner = new Map<string, ActionItem[]>();
    for (const item of othersOpen) {
      const owner = item.owner && item.owner.trim() ? item.owner.trim() : 'Unclear';
      const list = byOwner.get(owner);
      if (list) list.push(item);
      else byOwner.set(owner, [item]);
    }
    const owners = Array.from(byOwner.keys()).sort((a, b) => {
      if (a === 'Unclear') return 1;
      if (b === 'Unclear') return -1;
      return a.localeCompare(b);
    });
    return owners.map((owner) => {
      const list = byOwner.get(owner) ?? [];
      list.sort(newestMeetingFirst);
      return { key: owner, title: owner, items: list };
    });
  }, [othersOpen]);

  const renderRow = (item: ActionItem) => (
    <ActionRow
      key={item.id}
      item={item}
      today={today}
      showOwnerAction={tab === 'others'}
      onToggle={handleToggle}
      onRemove={(i) => void handleRemove(i)}
      onEditTask={(i, task) => void handleEditTask(i, task)}
      onMakeMine={(i) => void handleMakeMine(i)}
    />
  );

  const renderGroups = (groups: Group[]) =>
    groups.map((g) => (
      <div key={g.key} className="mb-4">
        <div
          className={cn(
            'px-3 pb-1 text-xs font-semibold uppercase tracking-wide',
            g.danger ? 'text-red-600' : 'text-gray-500'
          )}
        >
          {g.title} <span className="font-normal">({g.items.length})</span>
        </div>
        {g.items.map(renderRow)}
      </div>
    ));

  const empty = (text: string) => <div className="px-3 py-8 text-center text-sm text-gray-500">{text}</div>;

  return (
    <div className="pb-32 pt-2">
      <div className="mb-3 flex items-center justify-between px-3">
        <h2 className="text-lg font-semibold text-gray-900">Action items</h2>
        <span className="text-sm text-gray-500">{openItems.length} open</span>
      </div>

      <div className="mb-3 px-3">
        <Tabs value={tab} onValueChange={(v) => setTab(v as TabKey)}>
          <TabsList>
            <TabsTrigger value="mine">Mine ({mineOpen.length})</TabsTrigger>
            <TabsTrigger value="others">Others ({othersOpen.length})</TabsTrigger>
            <TabsTrigger value="done">Done ({doneItems.length})</TabsTrigger>
          </TabsList>
        </Tabs>
      </div>

      {tab === 'mine' && (
        <div className="mb-4 flex items-center gap-2 px-3">
          <Plus className="h-4 w-4 shrink-0 text-gray-400" />
          <Input
            value={newTask}
            onChange={(e) => setNewTask(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleAdd();
            }}
            placeholder="Add a to-do… (e.g. Call bank by Friday)"
            className="h-9 text-sm"
          />
        </div>
      )}

      {tab === 'mine' &&
        (mineGroups.length > 0
          ? renderGroups(mineGroups)
          : loaded && empty("No open action items. They'll appear here after your next meeting."))}

      {tab === 'others' &&
        (otherGroups.length > 0
          ? renderGroups(otherGroups)
          : loaded && empty('Nothing is waiting on anyone else.'))}

      {tab === 'done' &&
        (doneItems.length > 0 ? <div>{doneItems.map(renderRow)}</div> : loaded && empty('Nothing ticked off yet.'))}
    </div>
  );
}
