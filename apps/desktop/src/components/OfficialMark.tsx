import { Icon, type IconProps } from "@chakra-ui/react";
import { LuBadgeCheck } from "react-icons/lu";

/** The mark of a picture from the theme's own makers. Say so in words beside it, or in the label
 * of what it's on. */
export function OfficialMark(props: IconProps) {
  return (
    <Icon color="blue.contrast" fill="blue.solid" aria-hidden {...props}>
      <LuBadgeCheck />
    </Icon>
  );
}
