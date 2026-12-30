import { isMessageKey, t } from './i18n';

type Version = { sha256: string; bytes: number; encoding: string; lines: string };
export type SourceFile = {
  id: number; path: string; root: number; disk: Version | null; active: Version; editor: number | null;
  vcs: { disk: string; staged: boolean | null; index_blob: string | null; head_blob: string | null };
};
export type Report = {
  task_id: number; epoch: number; roots: string[]; exclusions: string[]; bytes: number; complete: boolean;
  git: Array<{
    state: string; branch: string | null; head: string | null; index_version: string | null;
    deleted: { path: string; staged: boolean }[];
  }>;
  files: SourceFile[]; skips: { root: number | null; path: string | null; reason: string }[]; skip_count: number;
};
export type Preview = { text: string; truncated: boolean };

export function label(name: string) {
  const key = 'project.' + name;
  return isMessageKey(key) ? t(key) : t('project.unreadable');
}
export function changed(f: SourceFile) {
  return !!f.vcs.staged || f.editor !== null || ['modified', 'newlines', 'untracked', 'editor_only'].includes(f.vcs.disk);
}
export function encoding(v: Version) {
  const code = ({ utf8: 'UTF-8', utf8_bom: 'UTF-8 BOM', utf16_le: 'UTF-16 LE', utf16_be: 'UTF-16 BE' } as Record<string, string>)[v.encoding];
  return [code, v.lines === 'none' ? '' : v.lines.toUpperCase()].filter(Boolean).join(' · ');
}
export function displayName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}
