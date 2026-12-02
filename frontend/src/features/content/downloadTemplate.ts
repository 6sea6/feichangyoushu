import { commands } from "../../service";

export async function downloadTemplate(
  ids: number[] | undefined,
  toast: (m: string, e?: boolean) => void,
) {
  try {
    if (!(await commands.content_template_export({ questionIds: ids ?? [] }))) return;
    toast("填写模板已导出，请按项目 AI 填写说明处理");
  } catch (e) {
    toast((e as Error).message, true);
  }
}
