export async function chooseOption(page, trigger, value) {
  await trigger.click();
  await page.getByRole('option').and(page.locator(`[data-option-value=${JSON.stringify(value)}]`)).click();
}
