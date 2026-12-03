import { invoke, isTauri } from '@tauri-apps/api/core';
import type {
  SaveDraftRequest,
  SubmitRequest,
  ViewSnapshot,
} from './generated/desktop-contract';

export const hasNativeHost = isTauri;

export const desktop = {
  snapshot: () => invoke<ViewSnapshot>('view_snapshot'),
  createInstance: () => invoke<ViewSnapshot>('create_instance'),
  checkSetup: () => invoke<ViewSnapshot>('check_setup'),
  connect: () => invoke<ViewSnapshot>('connect'),
  submit: (request: SubmitRequest) =>
    invoke<ViewSnapshot>('submit', { request }),
  cancel: (submit: string) => invoke<ViewSnapshot>('cancel', { submit }),
  reconcile: () => invoke<ViewSnapshot>('reconcile'),
  saveDraft: (request: SaveDraftRequest) =>
    invoke<ViewSnapshot>('save_draft', { request }),
};
