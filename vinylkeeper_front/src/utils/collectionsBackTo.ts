import {
  COLLECTIONS_TAB_PARAM,
  COMMUNITY_COLLECTIONS_URL,
  COMMUNITY_TAB_VALUE,
  EGlobalUrls,
} from "@utils/GlobalUrls";

/** The list the user came from, as set by the collections lists when opening a collection. */
export function listCameFrom(state: unknown): string | null {
  const backTo = (state as { backTo?: unknown } | null)?.backTo;
  if (typeof backTo !== "string") return null;
  const isCollectionsList = backTo === EGlobalUrls.COLLECTIONS || backTo.startsWith(`${EGlobalUrls.COLLECTIONS}?`);
  return isCollectionsList ? backTo : null;
}

/** The member just blocked, whose cards fade out of the community list on arrival */
export interface BlockedOwnerState {
  blockedOwnerUuid: string;
}

export function blockedOwnerOf(state: unknown): string | null {
  const uuid = (state as Partial<BlockedOwnerState> | null)?.blockedOwnerUuid;
  return typeof uuid === "string" && uuid ? uuid : null;
}

/** After a block: the community list the user came from (its page and sort kept), or its first page */
export function communityListAfterBlock(state: unknown): string {
  const backTo = listCameFrom(state);
  const isCommunity =
    backTo !== null && new URLSearchParams(backTo.split("?")[1] ?? "").get(COLLECTIONS_TAB_PARAM) === COMMUNITY_TAB_VALUE;
  return isCommunity ? backTo : COMMUNITY_COLLECTIONS_URL;
}
