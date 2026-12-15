// What the clone dialog accepts (pure, tested in `scripts/git-url.test.mjs`).

export interface CloneTarget {
  /** The URL handed to `git clone`. */
  url: string;
  /** Shown under the field when it differs from what was typed, e.g. for `owner/repo`. */
  expanded: boolean;
}

/** GitHub pages below a repository (`/tree/main/…`, `/blob/…`, `/issues` …) that aren't part of its URL. */
const GITHUB_SUBPAGE = /^(tree|blob|commits?|issues|pulls?|actions|releases|tags|branches|wiki|settings|archive|raw)$/;
const NAME = /^[A-Za-z0-9_.-]+$/;

/**
 * Turns what people paste into a clone URL: `owner/repo` and
 * `github.com/owner/repo` become `https://github.com/owner/repo.git`, and a
 * link to a file, folder or branch on GitHub (`…/tree/main/chapters`) leads
 * to its repository. Anything else (GitLab, Overleaf, `git@host:path`, other
 * servers) is passed on as typed. `null` for an empty field.
 */
export function cloneTarget(input: string): CloneTarget | null {
  const raw = input.trim();
  if (!raw) return null;
  const typed = { url: raw, expanded: false };

  // owner/repo, the short form GitHub shows on every repository page.
  const short = raw.replace(/\/+$/, "").match(/^([^/\s:@]+)\/([^/\s:@]+)$/);
  if (short && NAME.test(short[1]) && NAME.test(short[2]) && !short[1].startsWith(".") && !/\.(com|org|net|io|eu|de)$/i.test(short[1])) {
    return { url: `https://github.com/${short[1]}/${repoName(short[2])}.git`, expanded: true };
  }

  const m = raw.match(/^(?:https?:\/\/)?(?:www\.)?github\.com\/([^/?#\s]+)\/([^/?#\s]+)(\/[^?#\s]*)?(?:[?#]\S*)?$/i);
  if (!m) return typed;
  const [, owner, repo, rest = ""] = m;
  if (!NAME.test(owner) || !NAME.test(repo)) return typed;
  const sub = rest.split("/").filter(Boolean);
  if (sub.length > 0 && !GITHUB_SUBPAGE.test(sub[0])) return typed;
  const url = `https://github.com/${owner}/${repoName(repo)}.git`;
  return { url, expanded: url !== raw };
}

function repoName(r: string): string {
  return r.replace(/\.git$/i, "");
}
