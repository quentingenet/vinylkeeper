import { logger } from "@utils/logger";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { collectionApiService } from "@services/CollectionApiService";
import type { PaginatedCollectionListResponse } from "@models/Collection";
import { queryKeys } from "@utils/queryKeys";

/**
 * Like or unlike a collection. The lists on screen keep their order and take the new count, without being
 * fetched again: the most liked are sorted anew at the next load of the page.
 */
export function useCollectionLike(collectionId: number) {
  const queryClient = useQueryClient();

  const showLike = (isLiked: boolean) => {
    for (const queryKey of [queryKeys.collections.all(), queryKeys.collections.public.all()]) {
      queryClient.setQueriesData<PaginatedCollectionListResponse>({ queryKey }, (list) =>
        list?.items?.some((item) => item.id === collectionId && item.is_liked_by_user !== isLiked)
          ? {
              ...list,
              items: list.items.map((item) =>
                item.id === collectionId
                  ? {
                      ...item,
                      is_liked_by_user: isLiked,
                      likes_count: Math.max(0, item.likes_count + (isLiked ? 1 : -1)),
                    }
                  : item
              ),
            }
          : list
      );
      void queryClient.invalidateQueries({ queryKey, refetchType: "none" });
    }
    void queryClient.invalidateQueries({ queryKey: queryKeys.collections.detail(collectionId), refetchType: "none" });
  };

  const likeMutation = useMutation({
    mutationFn: () => collectionApiService.likeCollection(collectionId),
    onSuccess: () => showLike(true),
    onError: (error) => {
      logger.error("Error liking collection:", error);
    },
  });

  const unlikeMutation = useMutation({
    mutationFn: () => collectionApiService.unlikeCollection(collectionId),
    onSuccess: () => showLike(false),
    onError: (error) => {
      logger.error("Error unliking collection:", error);
    },
  });

  return {
    like: likeMutation.mutate,
    unlike: unlikeMutation.mutate,
    isLiking: likeMutation.isPending,
    isUnliking: unlikeMutation.isPending,
    likeError: likeMutation.error,
    unlikeError: unlikeMutation.error,
  };
}
